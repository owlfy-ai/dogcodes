use super::scheduler::{Decision, decide, validate};
use super::*;
use agent_domain::{ArtifactId, ExecutorRef, ProjectId, ProviderId, RunId, TurnId};
use agent_protocol::workflow::{Access, Node, NodeKind};

fn plan() -> Plan {
    let mut nodes = vec![];
    for (id, provider) in [
        ("a", "claude"),
        ("b", "codex"),
        ("c", "gemini"),
        ("judge", "claude"),
    ] {
        let judge = id == "judge";
        nodes.push(Node {
            id: id.into(),
            kind: if judge {
                NodeKind::Evaluate
            } else {
                NodeKind::Propose
            },
            instruction: if judge {
                "评选".into()
            } else {
                "独立提案".into()
            },
            executor: ExecutorRef {
                provider_id: ProviderId::parse(provider).unwrap(),
                installation_id: Some(provider.into()),
                account_id: None,
            },
            model: None,
            permission_mode: "read-only".into(),
            access: Access::ReadOnly,
            after: vec![],
            inputs: if judge {
                vec!["a".into(), "b".into(), "c".into()]
            } else {
                vec![]
            },
        });
    }
    Plan {
        memories: vec![],
        revision: 1,
        project_id: ProjectId::new(),
        project_version: 1,
        target_id: None,
        parent_task_id: None,
        goal: "钵钵虾订单统计".into(),
        deliverable: "judge".into(),
        delivery: None,
        additional_deliverables: vec![],
        max_parallel: 3,
        max_attempts: 2,
        nodes,
    }
}

fn start(plan: Plan) -> Workflow {
    apply(
        None,
        WorkflowId::new(),
        Change::Started {
            plan,
            actor: ActorRef::LocalUser,
        },
        0,
    )
    .unwrap()
}

fn step(w: &mut Workflow, change: Change) {
    *w = apply(Some(w.clone()), w.id.clone(), change, 1).unwrap();
}

fn claim(w: &Workflow, id: &str) -> Change {
    let node = w.plan.nodes.iter().find(|n| n.id == id).unwrap();
    Change::Claimed {
        node: id.into(),
        number: w.current(id).map_or(1, |a| a.number + 1),
        task_id: TaskId::new(),
        inputs: scheduler::inputs(w, node).unwrap(),
        create_fingerprint: "bound".into(),
        manual: false,
    }
}

fn launch(w: &mut Workflow, id: &str) {
    step(w, claim(w, id));
    let number = w.current(id).unwrap().number;
    step(
        w,
        Change::Created {
            node: id.into(),
            number,
            task_version: 1,
            submit_fingerprint: "submit".into(),
        },
    );
    step(
        w,
        Change::Bound {
            node: id.into(),
            number,
            binding: Binding {
                turn_id: TurnId::new(),
                run_id: RunId::new(),
                queued_sequence: w.version * 10,
            },
        },
    );
}

fn success(w: &Workflow, id: &str) -> Change {
    Change::Settled {
        node: id.into(),
        number: w.current(id).unwrap().number,
        source_sequence: Some(w.version * 10 + 1),
        outcome: Outcome::Succeeded {
            report: Report {
                artifact_id: ArtifactId::new(),
                sha256: "a".repeat(64),
                bytes: 20,
            },
        },
    }
}

#[test]
fn fan_in_consumes_three_current_reports_once_in_every_order() {
    for order in [
        ["a", "b", "c"],
        ["a", "c", "b"],
        ["b", "a", "c"],
        ["b", "c", "a"],
        ["c", "a", "b"],
        ["c", "b", "a"],
    ] {
        let mut w = start(plan());
        for id in ["a", "b", "c"] {
            launch(&mut w, id);
        }
        for id in order {
            assert!(matches!(decide(&w, 1, 3)["judge"], Decision::WaitingFor(_)));
            let event = success(&w, id);
            step(&mut w, event.clone());
            assert!(apply(Some(w.clone()), w.id.clone(), event, 1).is_err());
        }
        assert_eq!(decide(&w, 1, 3)["judge"], Decision::Claim);
        launch(&mut w, "judge");
        let judge = w.current("judge").unwrap();
        assert_eq!(judge.inputs.len(), 3);
        assert_ne!(judge.task_id, w.current("a").unwrap().task_id);
        assert!(apply(Some(w.clone()), w.id.clone(), claim(&w, "judge"), 1).is_err());
        let change = success(&w, "judge");
        step(&mut w, change);
        assert_eq!(w.status, Status::Completed);
    }
}

#[test]
fn invalid_graph_and_unsafe_permissions_never_enter_execution() {
    let mut bad = plan();
    bad.nodes[0].after.push("judge".into());
    assert!(validate(&bad).is_err());
    bad.nodes[0].after = vec!["ghost".into()];
    assert!(validate(&bad).is_err());
    bad = plan();
    bad.nodes[3].inputs.pop();
    assert!(validate(&bad).is_err());
    bad = plan();
    bad.nodes[1].id = "a".into();
    assert!(validate(&bad).is_err());
    bad = plan();
    bad.nodes[1].permission_mode = "full-access".into();
    assert!(validate(&bad).is_err());
    bad = plan();
    for node in &mut bad.nodes[..2] {
        node.kind = NodeKind::Implement;
        node.access = Access::Write;
    }
    assert!(validate(&bad).is_err());
}

#[test]
fn pause_and_cancel_do_not_forget_already_accepted_work() {
    let mut w = start(plan());
    let change = claim(&w, "a");
    step(&mut w, change);
    step(&mut w, Change::Paused);
    assert_eq!(decide(&w, 1, 3)["b"], Decision::Paused);
    step(&mut w, Change::Resumed);
    step(&mut w, Change::CancelRequested);
    assert!(apply(Some(w.clone()), w.id.clone(), claim(&w, "b"), 1).is_err());
    assert_eq!(w.status, Status::Cancelling);
    step(
        &mut w,
        Change::Settled {
            node: "a".into(),
            number: 1,
            source_sequence: None,
            outcome: Outcome::Cancelled,
        },
    );
    assert_eq!(w.status, Status::Cancelled);
}

#[test]
fn claims_hold_capacity_and_independent_nodes_can_continue() {
    let mut plan = plan();
    plan.max_parallel = 2;
    let mut w = start(plan);
    assert_eq!(decide(&w, 1, 1)["b"], Decision::Capacity);
    launch(&mut w, "a");
    let change = claim(&w, "b");
    step(&mut w, change);
    assert_eq!(decide(&w, 1, 3)["c"], Decision::Capacity);
    let change = success(&w, "a");
    step(&mut w, change);
    assert_eq!(decide(&w, 1, 3)["c"], Decision::Claim);
}

#[test]
fn backoff_expires_once_and_late_results_cannot_replace_a_new_attempt() {
    let mut w = start(plan());
    let change = claim(&w, "b");
    step(&mut w, change);
    let failed = Change::Settled {
        node: "b".into(),
        number: 1,
        source_sequence: None,
        outcome: Outcome::Refused {
            reason: "offline".into(),
        },
    };
    step(&mut w, failed.clone());
    assert_eq!(decide(&w, 1000, 3)["b"], Decision::Backoff(1001));
    assert_eq!(decide(&w, 1001, 3)["b"], Decision::Claim);
    let next = claim(&w, "b");
    w = apply(Some(w.clone()), w.id.clone(), next, 1001).unwrap();
    assert!(apply(Some(w.clone()), w.id.clone(), failed, 1002).is_err());
    step(
        &mut w,
        Change::Settled {
            node: "b".into(),
            number: 2,
            source_sequence: None,
            outcome: Outcome::Refused {
                reason: "offline".into(),
            },
        },
    );
    assert_eq!(decide(&w, 9999, 3)["b"], Decision::NeedsAttention);
}

#[test]
fn interrupted_execution_never_auto_retries() {
    let mut w = start(plan());
    launch(&mut w, "a");
    step(
        &mut w,
        Change::Settled {
            node: "a".into(),
            number: 1,
            source_sequence: Some(100),
            outcome: Outcome::Unknown {
                reason: "host_interrupted".into(),
            },
        },
    );
    assert_eq!(decide(&w, i64::MAX, 3)["a"], Decision::NeedsAttention);
    assert_eq!(decide(&w, 10, 3)["b"], Decision::Claim);
    assert!(matches!(
        decide(&w, 10, 3)["judge"],
        Decision::WaitingFor(_)
    ));
    step(&mut w, Change::CancelRequested);
    assert_eq!(w.status, Status::Cancelled);
    assert!(matches!(
        w.current("a").unwrap().phase,
        Phase::Unknown { .. }
    ));
}

#[test]
fn independent_reports_finish_only_after_both_succeed_in_either_order() {
    let mut reports = plan();
    reports.nodes.truncate(2);
    reports.deliverable = "a".into();
    reports.additional_deliverables = vec!["b".into()];
    for [first, second] in [["a", "b"], ["b", "a"]] {
        let mut w = start(reports.clone());
        launch(&mut w, first);
        launch(&mut w, second);
        let event = success(&w, first);
        step(&mut w, event);
        assert_eq!(w.status, Status::Active);
        let event = success(&w, second);
        step(&mut w, event);
        assert_eq!(w.status, Status::Completed);
    }
    for invalid_id in ["a", "ghost"] {
        let mut bad = reports.clone();
        bad.additional_deliverables = vec![invalid_id.into()];
        assert!(validate(&bad).is_err());
    }
    reports.nodes[0].kind = NodeKind::Implement;
    reports.nodes[0].access = Access::Write;
    reports.nodes[0].permission_mode = "default".into();
    assert!(validate(&reports).is_err());
}

#[test]
fn integration_rejects_stale_evidence_and_interrupted_checks_hold_review() {
    use agent_protocol::workflow::{Check, DeliveryPolicy, Revision, Verification};
    use delivery::Step;
    let mut p = plan();
    p.nodes.truncate(2);
    p.nodes[0].access = Access::Write;
    p.nodes[0].permission_mode = "default".into();
    p.nodes[0].kind = NodeKind::Implement;
    p.nodes[1].kind = NodeKind::Review;
    p.nodes[1].inputs = vec!["a".into()];
    p.deliverable = "b".into();
    let base = "a".repeat(40);
    let head = "b".repeat(40);
    p.delivery = Some(DeliveryPolicy {
        base: base.clone(),
        candidates: false,
        max_reworks: 1,
        checks: vec![Check::Node],
    });
    let mut w = start(p);
    let change = |step| Change::Delivery { step };
    step(
        &mut w,
        change(Step::Prepared {
            directory: std::env::temp_dir().to_string_lossy().into_owned(),
        }),
    );
    launch(&mut w, "a");
    let done = success(&w, "a");
    step(&mut w, done);
    assert_ne!(decide(&w, 1, 3)["b"], Decision::Claim);
    step(
        &mut w,
        change(Step::Integrated {
            revision: Revision {
                node: "a".into(),
                attempt: 1,
                base: base.clone(),
                source: head.clone(),
                before: base.clone(),
                result: head.clone(),
                files: vec!["feature.js".into()],
            },
        }),
    );
    step(&mut w, change(Step::Checking));
    assert_ne!(decide(&w, 1, 3)["b"], Decision::Claim);
    for (round, revision) in [(1, base), (2, head.clone()), (1, head)] {
        let evidence = Verification {
            round,
            head: revision,
            check: Check::Node,
            definition: "obsolete".into(),
            command: "node --test".into(),
            environment: "old".into(),
            at: 1,
            exit: Some(0),
            output: "# pass 1".into(),
        };
        assert!(
            apply(
                Some(w.clone()),
                w.id.clone(),
                change(Step::Checked { evidence }),
                1
            )
            .is_err()
        );
    }
    step(
        &mut w,
        change(Step::Blocked {
            reason: "test_interrupted".into(),
        }),
    );
    assert_eq!(w.status, Status::NeedsAttention);
    let d = w.delivery.unwrap();
    assert!(!d.checking && !d.ready && d.checks.is_empty());
}
