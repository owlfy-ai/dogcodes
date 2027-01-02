use super::scheduler::{Decision, decide, validate};
use super::*;
use agent_domain::{ArtifactId, ExecutorRef, ProjectId, ProviderId, RunId, TurnId};
use agent_protocol::workflow::{Access, Node, NodeKind};

pub(super) fn plan() -> Plan {
    let mut nodes = vec![];
    for (id, provider) in [
        ("a", "claude"),
        ("b", "codex"),
        ("c", "gemini"),
        ("judge", "claude"),
    ] {
        let judge = id == "judge";
        nodes.push(Node {
            pinned: false,
            routing: None,
            specialty: None,
            thinking: None,
            devices: std::collections::BTreeSet::new(),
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
        attachments: vec![],
        schedule: None,
        bot_id: None,
        full_access: false,
        supervision: None,
        memories: vec![],
        revision: 1,
        project_id: ProjectId::new(),
        project_version: 1,
        target_id: None,
        parent_task_id: None,
        goal: "钵钵虾订单统计".into(),
        deliverable: "judge".into(),
        delivery: None,
        upstream: vec![],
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
            plan: Box::new(plan),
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
        number: w
            .current(id)
            .map_or_else(|| w.attempt_offset(id) + 1, |a| a.number + 1),
        task_id: TaskId::new(),
        inputs: scheduler::inputs(w, node).unwrap(),
        create_fingerprint: "bound".into(),
        manual: false,
    }
}

fn launch(w: &mut Workflow, id: &str) {
    step(w, claim(w, id));
    bind_claim(w, id);
}

fn bind_claim(w: &mut Workflow, id: &str) {
    let number = w.current(id).unwrap().number;
    step(
        w,
        Change::Created {
            resume_tree: None,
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
    assert!(apply(Some(w.clone()), w.id.clone(), Change::Continued, 2).is_err());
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
        shadow: None,
        source_head: None,
        ui_runtime: None,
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
    {
        let mut copy = w.clone();
        copy.plan.delivery.as_mut().unwrap().checks = vec![Check::Cargo];
        let failure = |round, revision: &str| Verification {
            screenshots: Default::default(),
            cases: String::new(),
            round,
            head: revision.into(),
            check: Check::Cargo,
            definition: delivery::verify::definition(Check::Cargo, revision, "test"),
            command: "cargo test --workspace --locked".into(),
            environment: "test".into(),
            at: 1,
            exit: Some(101),
            output: "FAILED example assertion".into(),
        };
        step(
            &mut copy,
            change(Step::Compared {
                original: failure(0, &base),
                candidate: failure(1, &head),
            }),
        );
        assert!(!delivery::held(&copy, &copy.plan.nodes[1]));
        assert!(!delivery::passed(
            copy.plan.delivery.as_ref().unwrap(),
            copy.delivery.as_ref().unwrap(),
            &copy.plan
        ));
        copy.delivery
            .as_mut()
            .unwrap()
            .checks
            .iter_mut()
            .find(|v| v.round == 1)
            .unwrap()
            .output
            .push_str(" changed");
        assert!(delivery::held(&copy, &copy.plan.nodes[1]));
    }
    assert_ne!(decide(&w, 1, 3)["b"], Decision::Claim);
    for (round, revision) in [(1, base), (2, head.clone()), (1, head)] {
        let evidence = Verification {
            screenshots: std::collections::BTreeMap::new(),
            cases: String::new(),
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

fn supervised() -> Plan {
    use agent_protocol::workflow::{Check, DeliveryPolicy, Supervision};
    let mut p = plan();
    p.nodes.truncate(2);
    p.nodes[0].access = Access::Write;
    p.nodes[0].permission_mode = "default".into();
    p.nodes[0].kind = NodeKind::Implement;
    p.nodes[1].kind = NodeKind::Review;
    p.nodes[1].inputs = vec!["a".into()];
    p.deliverable = "b".into();
    p.delivery = Some(DeliveryPolicy {
        shadow: None,
        source_head: None,
        ui_runtime: None,
        base: "a".repeat(40),
        candidates: false,
        max_reworks: 1,
        checks: vec![Check::Node],
    });
    p.supervision = Some(Box::new(Supervision {
        assessment: None,
        backup_executor: None,
        takeover_executors: vec![],
        executor: p.nodes[0].executor.clone(),
        model: None,
        thinking: None,
        criteria: vec![],
        max_minutes: 10,
        max_starts: 4,
        max_turns: 3,
        stall_minutes: 1,
        recall: false,
        delay_minutes: 0,
        patrol_minutes: 0,
        patrol_count: 0,
        watch_pr: None,
        parent: None,
        companions: vec![],
    }));
    p
}

#[test]
fn phone_write_excludes_full_access_and_all_device_surfaces() {
    use agent_protocol::workflow::{Check, Device, UiRuntime};
    let mut p = supervised();
    p.delivery.as_mut().unwrap().checks.push(Check::Acceptance);
    assert!(!bot::desktop_only(&p));
    p.full_access = true;
    assert!(bot::desktop_only(&p));
    p.full_access = false;
    for device in [Device::Browser, Device::Computer, Device::Phone] {
        p.nodes[0].devices.insert(device);
        assert!(bot::desktop_only(&p));
        p.nodes[0].devices.clear();
    }
    p.delivery.as_mut().unwrap().ui_runtime = Some(UiRuntime::Electron);
    assert!(bot::desktop_only(&p));
    let mut root = supervised();
    root.supervision
        .as_mut()
        .unwrap()
        .companions
        .push(agent_protocol::workflow::Companion {
            id: WorkflowId::new(),
            plan: p,
        });
    assert!(bot::desktop_only(&root));
}

#[test]
fn coordinator_recovery_fences_old_tickets_and_caps_turns() {
    use agent_protocol::workflow::{Directive, Signal};
    use coordinator::Event;
    let change = |event| Change::Coordination { event };
    let decide = |ticket, action: &str| {
        let decision: Directive =
            serde_json::from_value(serde_json::json!({"action":action,"summary":"是否需要取整？"}))
                .unwrap();
        change(Event::Decide {
            ticket,
            decision,
            message_ids: std::collections::BTreeMap::new(),
        })
    };
    let mut w = start(supervised());
    let wake = || {
        change(Event::Wake {
            signal: Signal::Reports {
                tasks: std::collections::BTreeMap::new(),
            },
        })
    };
    step(&mut w, wake());
    let original = w.version;
    step(&mut w, change(Event::Lease));
    step(&mut w, change(Event::Lease));
    assert!(
        apply(
            Some(w.clone()),
            w.id.clone(),
            decide(original, "proceed"),
            2
        )
        .is_err()
    );
    let ticket = w.version;
    step(&mut w, decide(ticket, "ask_user"));
    assert_eq!(w.status, Status::NeedsAttention);
    assert!(coordinator::held(&w));
    step(
        &mut w,
        change(Event::Resolve {
            reply: "取整".into(),
        }),
    );
    let fresh = w.version;
    step(&mut w, change(Event::Lease));
    assert!(
        apply(
            Some(w.clone()),
            w.id.clone(),
            decide(fresh, "proceed"),
            600_001
        )
        .is_err()
    );
    step(&mut w, decide(fresh, "proceed"));
    assert!(!coordinator::held(&w));
    assert_eq!(w.desk.as_ref().unwrap().turns, 3);
    assert!(apply(Some(w.clone()), w.id.clone(), wake(), 3).is_err());
}

#[test]
fn coordinator_rejects_cycles_and_permission_escalation() {
    use agent_protocol::workflow::{Directive, Signal};
    use coordinator::Event;
    let mut w = start(supervised());
    step(
        &mut w,
        Change::Coordination {
            event: Event::Wake {
                signal: Signal::Reports {
                    tasks: std::collections::BTreeMap::new(),
                },
            },
        },
    );
    let ticket = w.version;
    step(
        &mut w,
        Change::Coordination {
            event: Event::Lease,
        },
    );
    for edit in [
        serde_json::json!({"id":"a","template":"a","inputs":["b"],"instruction":"cycle"}),
        serde_json::json!({"id":"b","template":"a","inputs":["a"],"instruction":"turn reviewer into writer"}),
        serde_json::json!({"id":"c","template":"a","before":"b","inputs":["a"],"instruction":"escalate","permissionMode":"full-access"}),
    ] {
        if let Ok(decision) = serde_json::from_value::<Directive>(
            serde_json::json!({"action":"proceed","summary":"revise","edits":[edit]}),
        ) {
            let event = Event::Decide {
                ticket,
                decision,
                message_ids: std::collections::BTreeMap::new(),
            };
            assert!(
                apply(
                    Some(w.clone()),
                    w.id.clone(),
                    Change::Coordination { event },
                    2
                )
                .is_err()
            );
        }
    }
}

#[test]
fn delayed_group_cannot_dispatch_early_or_expand_outside_projects() {
    let mut p = supervised();
    p.supervision.as_mut().unwrap().delay_minutes = 5;
    let w = start(p.clone());
    let desk = w.desk.as_ref().unwrap();
    assert_eq!(desk.start_at, 300_000);
    assert_eq!(desk.deadline, 900_000);
    assert!(
        apply(
            Some(w.clone()),
            w.id.clone(),
            Change::Delivery {
                step: delivery::Step::Prepared {
                    directory: "/tmp".into()
                }
            },
            299_999
        )
        .is_err()
    );
    let mut child = supervised();
    child.project_id = p.project_id.clone();
    child.supervision.as_mut().unwrap().parent = Some(w.id);
    p.supervision
        .as_mut()
        .unwrap()
        .companions
        .push(agent_protocol::workflow::Companion {
            id: WorkflowId::new(),
            plan: child,
        });
    assert!(validate(&p).is_err());
}

#[test]
fn pr_watch_requires_matching_head_then_invalidates_on_new_feedback() {
    use agent_protocol::workflow::{Observation, PrTarget, Trigger};
    let mut p = supervised();
    p.supervision.as_mut().unwrap().watch_pr = Some(PrTarget {
        repository: "owner/repo".into(),
        number: 1,
        trigger: Trigger::Green,
    });
    let mut w = start(p);
    let observe = |state: &str, head: &str| Change::Coordination {
        event: coordinator::Event::Observed {
            observation: Some(Observation {
                state: state.into(),
                details: "ci".into(),
                head: head.repeat(40),
            }),
        },
    };
    assert!(!coordinator::can_prepare(&w, 1));
    assert!(apply(Some(w.clone()), w.id.clone(), observe("green", "b"), 1).is_err());
    step(&mut w, observe("green", "a"));
    assert!(coordinator::can_prepare(&w, 1));
    step(
        &mut w,
        Change::Delivery {
            step: delivery::Step::Prepared {
                directory: std::env::temp_dir().to_string_lossy().into_owned(),
            },
        },
    );
    let desk = w.desk.as_mut().unwrap();
    desk.triggered = true;
    desk.approved = Some("c".repeat(40));
    let w = apply(
        Some(w.clone()),
        w.id.clone(),
        observe("feedback", "a"),
        60_002,
    )
    .unwrap();
    let desk = w.desk.as_ref().unwrap();
    assert!(!desk.triggered && desk.approved.is_none() && !desk.pr_verified);
    assert!(coordinator::held(&w));
    let w = apply(
        Some(w.clone()),
        w.id.clone(),
        observe("pr_head_changed", "b"),
        120_003,
    )
    .unwrap();
    assert_eq!(w.status, Status::NeedsAttention);
}

#[test]
fn stalled_worker_interrupt_is_attempt_scoped_and_requires_a_terminal_receipt() {
    use coordinator::Event;
    let mut w = start(supervised());
    step(
        &mut w,
        Change::Delivery {
            step: delivery::Step::Prepared {
                directory: std::env::temp_dir().to_string_lossy().into_owned(),
            },
        },
    );
    launch(&mut w, "a");
    let task = w.current("a").unwrap().task_id.clone();
    let interrupt = || Change::Coordination {
        event: Event::Interrupt { task: task.clone() },
    };
    assert!(apply(Some(w.clone()), w.id.clone(), interrupt(), 2).is_err());
    w.desk.as_mut().unwrap().stalls.insert(task.clone(), 12);
    step(&mut w, interrupt());
    assert!(apply(Some(w.clone()), w.id.clone(), interrupt(), 2).is_err());
    assert_eq!(decide(&w, 2, 3)["a"], Decision::InProgress);
    let failed = Change::Settled {
        node: "a".into(),
        number: 1,
        source_sequence: Some(1000),
        outcome: Outcome::Failed {
            reason: "interrupted".into(),
        },
    };
    step(&mut w, failed);
    assert_eq!(w.status, Status::NeedsAttention);
}

#[test]
fn coordinator_cannot_restart_a_manually_stopped_worker() {
    use agent_protocol::workflow::Signal;
    use coordinator::Event;
    let mut w = start(supervised());
    step(
        &mut w,
        Change::Delivery {
            step: delivery::Step::Prepared {
                directory: std::env::temp_dir().to_string_lossy().into_owned(),
            },
        },
    );
    launch(&mut w, "a");
    let task = w.current("a").unwrap().task_id.clone();
    step(
        &mut w,
        Change::Settled {
            node: "a".into(),
            number: 1,
            source_sequence: Some(1000),
            outcome: Outcome::Failed {
                reason: "user_stopped".into(),
            },
        },
    );
    assert_eq!(decide(&w, 2000, 3)["a"], Decision::NeedsAttention);
    assert!(
        apply(
            Some(w.clone()),
            w.id.clone(),
            Change::Delivery {
                step: delivery::Step::Rework {
                    owners: std::collections::BTreeSet::from(["a".into()]),
                    feedback: "retry".into()
                }
            },
            2
        )
        .is_err()
    );
    // Even a replayed wake or an in-flight model decision must not bypass the stop.
    step(
        &mut w,
        Change::Coordination {
            event: Event::Wake {
                signal: Signal::Failed {
                    node: "a".into(),
                    task,
                    reason: "interrupted".into(),
                },
            },
        },
    );
    let ticket = w.version;
    step(
        &mut w,
        Change::Coordination {
            event: Event::Lease,
        },
    );
    let decision =
        serde_json::from_value(serde_json::json!({"action":"retry","summary":"resume"})).unwrap();
    assert!(
        apply(
            Some(w.clone()),
            w.id.clone(),
            Change::Coordination {
                event: Event::Decide {
                    ticket,
                    decision,
                    message_ids: std::collections::BTreeMap::new()
                }
            },
            2
        )
        .is_err()
    );
}

#[test]
fn unchanged_failed_commit_stops_an_automatic_repair_loop() {
    use agent_protocol::workflow::{Check, Verification};
    let mut w = start(supervised());
    step(
        &mut w,
        Change::Delivery {
            step: delivery::Step::Prepared {
                directory: std::env::temp_dir().to_string_lossy().into_owned(),
            },
        },
    );
    let d = w.delivery.as_mut().unwrap();
    d.round = 2;
    for round in 1..=2 {
        d.checks.push(Verification {
            screenshots: std::collections::BTreeMap::new(),
            head: d.head.clone(),
            round,
            check: Check::Node,
            definition: "v1".into(),
            command: "node --test".into(),
            environment: "test".into(),
            at: 1,
            exit: Some(1),
            output: "still failing".into(),
            cases: String::new(),
        });
    }
    let rework = delivery::Step::Rework {
        owners: std::collections::BTreeSet::from(["a".into()]),
        feedback: "failed".into(),
    };
    assert!(
        matches!(coordinator::intercept(&w,&rework),Some(coordinator::Event::Escalate{reason}) if reason=="no_progress")
    );
    let d = w.delivery.as_mut().unwrap();
    let mut baseline = d.checks[0].clone();
    baseline.round = 0;
    baseline.output = "not ok 1 - historical".into();
    d.checks.push(baseline);
    d.checks[0].output = "not ok 1 - historical\nnot ok 2 - first".into();
    d.checks[1].output = "not ok 1 - historical\nnot ok 2 - second".into();
    assert_eq!(delivery::recurring(d), 1);
    d.checks[0].output.push_str("\nnot ok 3 - second");
    assert_eq!(delivery::recurring(d), 2);
}

#[test]
fn desktop_and_phone_claims_serialize_while_web_and_ordinary_work_can_overlap() {
    use agent_protocol::workflow::Device::{Browser, Computer, Phone};
    for resource in [Computer, Phone] {
        let mut p = plan();
        p.nodes[0].devices = [resource, Browser].into();
        p.nodes[1].devices = [resource].into();
        p.nodes[2].devices = [Browser].into();
        let mut w = start(p);
        let d = decide(&w, 0, 8);
        assert_eq!(d["a"], Decision::Claim);
        assert_eq!(d["b"], Decision::Capacity);
        assert_eq!(d["c"], Decision::Claim);
        launch(&mut w, "a");
        assert_eq!(decide(&w, 0, 8)["b"], Decision::Capacity);
        let event = success(&w, "a");
        step(&mut w, event);
        assert_eq!(decide(&w, 0, 8)["b"], Decision::Claim);
    }
}

#[test]
fn device_grants_are_explicit_and_old_plan_wire_format_is_stable() {
    let mut value = serde_json::to_value(plan()).unwrap();
    assert!(value["nodes"][0].get("devices").is_none());
    let restored: Plan = serde_json::from_value(value.clone()).unwrap();
    assert!(!restored.requires_devices());
    value["nodes"][0]["devices"] = serde_json::json!(["history"]);
    assert!(serde_json::from_value::<Plan>(value.clone()).is_err());
    value["nodes"][0]["devices"] = serde_json::json!(["browser", "computer", "phone"]);
    let granted: Plan = serde_json::from_value(value.clone()).unwrap();
    assert!(granted.requires_devices());
    assert_eq!(serde_json::to_value(granted).unwrap(), value);
}

#[test]
fn coordinator_expires_only_the_finished_workers_pending_request() {
    use agent_protocol::workflow::{ConsultError, Signal};
    use coordinator::Event;
    let change = |event| Change::Coordination { event };
    let mut running = start(supervised());
    step(
        &mut running,
        Change::Delivery {
            step: delivery::Step::Prepared {
                directory: std::env::temp_dir().to_string_lossy().into_owned(),
            },
        },
    );
    launch(&mut running, "a");
    let task = running.current("a").unwrap().task_id.clone();
    for signal in [
        Signal::Question {
            node: "a".into(),
            task: task.clone(),
            serial: 1,
            text: "disk full".into(),
            purpose: None,
            to: None,
        },
        Signal::Stalled {
            node: "a".into(),
            task: task.clone(),
            sequence: 10,
        },
    ] {
        let mut w = running.clone();
        step(&mut w, change(Event::Wake { signal }));
        let ticket = w.version;
        step(&mut w, change(Event::Lease));
        let expire = change(Event::ExpireWake { ticket });
        let error = ConsultError {
            model: Some("model".into()),
            reason: "backendText.installDiskFull".into(),
        };
        for event in [
            Event::ConsultFailed {
                ticket,
                retry: true,
                error: error.clone(),
            },
            Event::ConsultFailed {
                ticket,
                retry: false,
                error,
            },
            Event::Escalate {
                reason: "coordinator_unavailable".into(),
            },
            Event::Decide {
                ticket,
                decision: serde_json::from_value(
                    serde_json::json!({"action":"ask_user","summary":"Free disk space"}),
                )
                .unwrap(),
                message_ids: Default::default(),
            },
        ] {
            let mut pending = w.clone();
            step(&mut pending, change(event));
            assert!(apply(Some(pending.clone()), pending.id.clone(), expire.clone(), 2).is_err());
            let done = success(&pending, "a");
            step(&mut pending, done);
            let mut saved: Workflow =
                serde_json::from_slice(&serde_json::to_vec(&pending).unwrap()).unwrap();
            assert!(
                apply(
                    Some(saved.clone()),
                    saved.id.clone(),
                    change(Event::ExpireWake { ticket: ticket + 1 }),
                    2
                )
                .is_err()
            );
            step(&mut saved, expire.clone());
            let desk = saved.desk.as_ref().unwrap();
            assert_eq!(saved.status, Status::Active);
            assert!(!coordinator::held(&saved));
            assert!(
                !desk.leased && desk.retry_consult_at.is_none() && desk.consult_error.is_none()
            );
            assert_eq!(desk.consult_failures, 0);
            assert_eq!(desk.turns, 1);
            assert!(!desk.seen.contains(&task));
            assert_eq!(pending.attempts, saved.attempts);
        }
        step(
            &mut w,
            change(Event::Escalate {
                reason: "coordination_deadline".into(),
            }),
        );
        let done = success(&w, "a");
        step(&mut w, done);
        assert!(apply(Some(w.clone()), w.id, expire, 2).is_err());
    }
}

#[test]
fn coordinator_backoff_survives_replay_and_rejects_stale_leases() {
    use agent_protocol::workflow::Signal;
    use coordinator::Event;
    let change = |event| Change::Coordination { event };
    let mut w = start(supervised());
    step(
        &mut w,
        change(Event::Wake {
            signal: Signal::Reports {
                tasks: std::collections::BTreeMap::new(),
            },
        }),
    );
    step(&mut w, change(Event::Lease));
    let ticket = w.desk.as_ref().unwrap().pending.as_ref().unwrap().ticket;
    step(&mut w, change(Event::RetryConsult));
    let saved = serde_json::to_vec(&w).unwrap();
    let restored: Workflow = serde_json::from_slice(&saved).unwrap();
    assert_eq!(
        restored.desk.as_ref().unwrap().retry_consult_at,
        Some(30001)
    );
    assert!(apply(Some(w.clone()), w.id.clone(), change(Event::Lease), 30000).is_err());
    let next = apply(Some(restored), w.id, change(Event::Lease), 30001).unwrap();
    let desk = next.desk.unwrap();
    assert_ne!(ticket, desk.pending.unwrap().ticket);
    assert_eq!(desk.turns, 2);
    assert!(desk.retry_consult_at.is_none());
}

#[test]
fn coordinator_rechecks_an_invalid_report_once_without_accepting_or_dispatching() {
    use agent_protocol::workflow::Signal;
    use coordinator::{Event, checked_decision};
    let change = |event| Change::Coordination { event };
    let mut w = start(supervised());
    let signal = Signal::Reports {
        tasks: std::collections::BTreeMap::new(),
    };
    step(
        &mut w,
        change(Event::Wake {
            signal: signal.clone(),
        }),
    );
    step(&mut w, change(Event::Lease));
    let ticket = |state: &Workflow| {
        state
            .desk
            .as_ref()
            .unwrap()
            .pending
            .as_ref()
            .unwrap()
            .ticket
    };
    let reply = |action: &str| {
        serde_json::from_value(serde_json::json!({
            "action":action,"summary":"review the report"
        }))
        .unwrap()
    };
    let retry = checked_decision(&w, ticket(&w), Some(reply("accept")), 1);
    assert!(matches!(retry, Event::RetryConsult));
    step(&mut w, change(retry));
    let mut w = apply(Some(w.clone()), w.id, change(Event::Lease), 30001).unwrap();
    let desk = w.desk.as_ref().unwrap();
    assert_eq!(desk.pending.as_ref().unwrap().signal, signal);
    assert!(desk.approved.is_none() && desk.history.is_empty() && w.attempts.is_empty());
    for answer in [None, Some(reply("accept"))] {
        assert!(matches!(checked_decision(&w, ticket(&w), answer, 30002),
            Event::Escalate { reason } if reason == "decision_invalid"));
    }
    let corrected = checked_decision(&w, ticket(&w), Some(reply("proceed")), 30002);
    w = apply(Some(w.clone()), w.id, change(corrected), 30002).unwrap();
    let desk = w.desk.unwrap();
    assert_eq!(desk.history.len(), 1);
    assert!(desk.pending.is_none() && desk.approved.is_none());
}

#[test]
fn patrol_retains_worker_results_and_recovery_never_loops() {
    use coordinator::Event;
    let mut w = start(supervised());
    let s = w.plan.supervision.as_mut().unwrap();
    s.patrol_minutes = 1;
    s.patrol_count = 1;
    step(
        &mut w,
        Change::Delivery {
            step: delivery::Step::Prepared {
                directory: std::env::temp_dir().to_string_lossy().into_owned(),
            },
        },
    );
    w.delivery.as_mut().unwrap().checking = true;
    let recover = || Change::Coordination {
        event: Event::RecoverCheck,
    };
    step(&mut w, recover());
    assert!(!w.delivery.as_ref().unwrap().checking);
    w.delivery.as_mut().unwrap().checking = true;
    assert!(apply(Some(w.clone()), w.id.clone(), recover(), 2).is_err());
    w.delivery.as_mut().unwrap().checking = false;
    let desk = w.desk.as_mut().unwrap();
    desk.patrol_at = Some(60000);
    desk.approved = Some(w.delivery.as_ref().unwrap().head.clone());
    let patrol = || Change::Coordination {
        event: Event::Patrol,
    };
    assert!(apply(Some(w.clone()), w.id.clone(), patrol(), 59999).is_err());
    let next = apply(Some(w.clone()), w.id.clone(), patrol(), 60000).unwrap();
    assert_eq!(
        next.delivery
            .as_ref()
            .unwrap()
            .pending
            .iter()
            .collect::<Vec<_>>(),
        ["b"]
    );
    assert!(next.desk.as_ref().unwrap().approved.is_none());
    assert!(apply(Some(next), w.id, patrol(), 60001).is_err());
}

#[test]
fn quota_reassignment_retains_attempt_identity_across_replay() {
    use agent_protocol::workflow::{Device, Signal};
    use coordinator::Event;
    let mut p = supervised();
    let mut alt = p.nodes[0].clone();
    alt.id = "substitute".into();
    alt.executor = p.nodes[1].executor.clone();
    p.nodes[1].inputs.push(alt.id.clone());
    p.nodes.insert(1, alt);
    let mut w = start(p);
    step(
        &mut w,
        Change::Delivery {
            step: delivery::Step::Prepared {
                directory: std::env::temp_dir().to_string_lossy().into_owned(),
            },
        },
    );
    launch(&mut w, "a");
    let task = w.current("a").unwrap().task_id.clone();
    let reason = "quota_exhausted".to_owned();
    step(
        &mut w,
        Change::Settled {
            node: "a".into(),
            number: 1,
            source_sequence: Some(1000),
            outcome: Outcome::Quota {
                resets_at_unix: Some(10),
            },
        },
    );
    let failed = w.plan.nodes[0].clone();
    let mut pinned = failed.clone();
    pinned.pinned = true;
    assert!(coordinator::quota_alternates(&w, &pinned).is_empty());
    let eligible = |w: &Workflow| coordinator::quota_alternates(w, &failed).len();
    assert_eq!(eligible(&w), 1);
    let mut unsafe_plan = w.clone();
    unsafe_plan.plan.nodes[1].devices.insert(Device::Phone);
    assert_eq!(eligible(&unsafe_plan), 0);
    unsafe_plan.plan.nodes[1].devices.clear();
    unsafe_plan.plan.nodes[1].executor.provider_id = failed.executor.provider_id.clone();
    assert_eq!(eligible(&unsafe_plan), 0);
    step(
        &mut w,
        Change::Coordination {
            event: Event::Wake {
                signal: Signal::Failed {
                    node: "a".into(),
                    task,
                    reason,
                },
            },
        },
    );
    let ticket = w.version;
    step(
        &mut w,
        Change::Coordination {
            event: Event::Lease,
        },
    );
    let decision = serde_json::from_value(serde_json::json!({
        "action":"retry","summary":"switch executor",
        "edits":[{"id":"a","template":"substitute","inputs":[],"instruction":failed.instruction}]
    }))
    .unwrap();
    let change = Change::Coordination {
        event: Event::Decide {
            ticket,
            decision,
            message_ids: std::collections::BTreeMap::new(),
        },
    };
    step(&mut w, change.clone());
    let mut restored: Workflow = serde_json::from_slice(&serde_json::to_vec(&w).unwrap()).unwrap();
    assert!(apply(Some(restored.clone()), w.id.clone(), change, 2).is_err());
    let mut retry = claim(&restored, "a");
    if let Change::Claimed { number, .. } = &mut retry {
        *number = 2;
    }
    step(&mut restored, retry);
    assert_eq!(
        restored.attempts["a"][0].executor.as_ref(),
        Some(&failed.executor)
    );
    assert_eq!(
        restored.attempts["a"][1].executor.as_ref(),
        Some(&w.plan.nodes[1].executor)
    );
    assert_ne!(
        restored.attempts["a"][0].task_id,
        restored.attempts["a"][1].task_id
    );

    coordinator::restore_workers(&mut restored, 15_000);
    assert_ne!(restored.plan.nodes[0].executor, failed.executor);
    restored.attempts.get_mut("a").unwrap()[1].phase = Phase::Succeeded {
        report: Report {
            artifact_id: ArtifactId::new(),
            sha256: "a".repeat(64),
            bytes: 42,
        },
    };
    coordinator::restore_workers(&mut restored, 15_000);
    assert_ne!(restored.plan.nodes[0].executor, failed.executor);
    restored
        .delivery
        .as_mut()
        .unwrap()
        .pending
        .insert("a".into());
    coordinator::restore_workers(&mut restored, 14_999);
    assert_ne!(restored.plan.nodes[0].executor, failed.executor);
    coordinator::restore_workers(&mut restored, 15_000);
    assert_eq!(restored.plan.nodes[0].executor, failed.executor);
    assert_eq!(restored.attempts["a"].len(), 2);
}

#[test]
fn coordinator_quota_handoff_waits_for_first_reset_and_fences_stale_callbacks() {
    use agent_protocol::workflow::Signal;
    use coordinator::Event;
    let mut p = supervised();
    let primary = p.nodes[0].executor.clone();
    let backup = p.nodes[1].executor.clone();
    p.supervision.as_mut().unwrap().backup_executor = Some(backup.clone());
    let mut w = start(p);
    let event = |event| Change::Coordination { event };
    step(
        &mut w,
        event(Event::Wake {
            signal: Signal::Reports {
                tasks: std::collections::BTreeMap::new(),
            },
        }),
    );
    step(&mut w, event(Event::Lease));
    let wake = |w: &Workflow| w.desk.as_ref().unwrap().pending.clone().unwrap();
    let first = wake(&w);
    assert_eq!(first.coordinator.as_ref(), Some(&primary));
    let exhausted = event(Event::CoordinatorQuota {
        ticket: first.ticket,
        resets_at_unix: Some(120),
    });
    step(&mut w, exhausted.clone());
    step(&mut w, event(Event::Lease));
    assert!(apply(Some(w.clone()), w.id.clone(), exhausted, 2).is_err());
    let second = wake(&w);
    assert_eq!(second.coordinator.as_ref(), Some(&backup));
    assert_eq!(first.signal, second.signal);
    step(
        &mut w,
        event(Event::CoordinatorQuota {
            ticket: second.ticket,
            resets_at_unix: Some(240),
        }),
    );
    let restored: Workflow = serde_json::from_slice(&serde_json::to_vec(&w).unwrap()).unwrap();
    assert_eq!(
        restored.desk.as_ref().unwrap().retry_consult_at,
        Some(125_000)
    );
    assert!(
        apply(
            Some(restored.clone()),
            w.id.clone(),
            event(Event::Lease),
            124_999
        )
        .is_err()
    );
    let next = apply(Some(restored), w.id, event(Event::Lease), 125_000).unwrap();
    assert_eq!(wake(&next).coordinator.as_ref(), Some(&primary));
    assert_eq!(next.desk.as_ref().unwrap().turns, 3);
    assert_ne!(wake(&next).ticket, second.ticket);
}

#[test]
fn automatic_takeover_only_leases_authorized_accounts_and_preserves_the_ticket_while_waiting() {
    use agent_protocol::workflow::Signal;
    use coordinator::Event;
    let mut p = supervised();
    let primary = p.nodes[0].executor.clone();
    let other = p.nodes[1].executor.clone();
    let mut same = primary.clone();
    same.account_id = Some("second".into());
    let mut unknown = other.clone();
    unknown.account_id = Some("not-approved".into());
    p.supervision.as_mut().unwrap().takeover_executors = vec![same.clone(), other.clone()];
    let mut w = start(p);
    let event = |event| Change::Coordination { event };
    let pending = |w: &Workflow| w.desk.as_ref().unwrap().pending.as_ref().unwrap().clone();
    let takeover = |executor| event(Event::Takeover { executor });
    step(
        &mut w,
        event(Event::Wake {
            signal: Signal::Reports {
                tasks: Default::default(),
            },
        }),
    );
    assert!(apply(Some(w.clone()), w.id.clone(), takeover(same.clone()), 1).is_err());
    step(&mut w, event(Event::Lease));
    let first = pending(&w);
    step(
        &mut w,
        event(Event::CoordinatorQuota {
            ticket: first.ticket,
            resets_at_unix: Some(90),
        }),
    );
    assert!(apply(Some(w.clone()), w.id.clone(), takeover(unknown), 1).is_err());
    step(&mut w, takeover(same.clone()));
    let second = pending(&w);
    assert_eq!(second.coordinator, Some(same.clone()));
    step(
        &mut w,
        event(Event::CoordinatorQuota {
            ticket: second.ticket,
            resets_at_unix: Some(60),
        }),
    );
    assert!(apply(Some(w.clone()), w.id.clone(), takeover(same.clone()), 1).is_err());
    step(&mut w, event(Event::AwaitQuota { until: 65_000 }));
    assert_eq!(pending(&w).ticket, second.ticket);
    let restored: Workflow = serde_json::from_slice(&serde_json::to_vec(&w).unwrap()).unwrap();
    assert!(
        apply(
            Some(restored.clone()),
            w.id.clone(),
            takeover(other),
            64_999
        )
        .is_err()
    );
    let resumed = apply(Some(restored), w.id, takeover(same.clone()), 65_000).unwrap();
    assert_eq!(pending(&resumed).coordinator, Some(same));
    assert_eq!(pending(&resumed).signal, first.signal);
}

#[test]
fn coordinator_quota_without_takeover_obeys_deadline_and_never_blindly_retries() {
    use agent_protocol::workflow::Signal;
    use coordinator::Event;
    let event = |event| Change::Coordination { event };
    for reset in [Some(60), Some(800), None, Some(i64::MAX)] {
        let mut w = start(supervised());
        step(
            &mut w,
            event(Event::Wake {
                signal: Signal::Reports {
                    tasks: std::collections::BTreeMap::new(),
                },
            }),
        );
        let ticket = w.version;
        step(&mut w, event(Event::Lease));
        step(
            &mut w,
            event(Event::CoordinatorQuota {
                ticket,
                resets_at_unix: reset,
            }),
        );
        let desk = w.desk.as_ref().unwrap();
        assert_eq!(desk.turns, 1);
        if reset == Some(60) {
            assert_eq!(desk.retry_consult_at, Some(65_000));
        } else {
            assert_eq!(
                desk.attention.as_deref(),
                Some("coordinator_quota_exhausted")
            );
        }
        assert!(apply(Some(w.clone()), w.id, event(Event::Lease), 10).is_err());
    }
}

#[test]
fn lone_worker_quota_waits_without_claiming_capacity() {
    let mut w = start(supervised());
    step(
        &mut w,
        Change::Delivery {
            step: delivery::Step::Prepared {
                directory: std::env::temp_dir().to_string_lossy().into_owned(),
            },
        },
    );
    launch(&mut w, "a");
    step(
        &mut w,
        Change::Settled {
            node: "a".into(),
            number: 1,
            source_sequence: Some(1000),
            outcome: Outcome::Quota {
                resets_at_unix: Some(60),
            },
        },
    );
    let restored: Workflow = serde_json::from_slice(&serde_json::to_vec(&w).unwrap()).unwrap();
    assert_eq!(restored.occupied(), 0);
    assert_eq!(decide(&restored, 64_999, 1)["a"], Decision::Backoff(65_000));
    assert_eq!(decide(&restored, 65_000, 1)["a"], Decision::Claim);
    step(&mut w, Change::Paused);
    assert_eq!(decide(&w, 65_000, 1)["a"], Decision::Paused);
}

#[test]
fn workflow_test_fixture_requires_own_project_and_a_live_login_block() {
    use agent_protocol::workflow::{Criterion, Requirement, TestProfile};
    let mut w = start(supervised());
    w.plan
        .supervision
        .as_mut()
        .unwrap()
        .criteria
        .push(Criterion {
            label: "Explore".into(),
            kind: Requirement::Explore,
        });
    step(
        &mut w,
        Change::Delivery {
            step: delivery::Step::Prepared {
                directory: std::env::temp_dir().to_string_lossy().into_owned(),
            },
        },
    );
    let mut profile = TestProfile {
        project_id: w.plan.project_id.clone(),
        account: "test-a".into(),
        dataset: "test-catalog".into(),
        search: "42".into(),
    };
    let resume = |p: &TestProfile| Change::Coordination {
        event: coordinator::Event::ResumeTest { profile: p.clone() },
    };
    assert!(apply(Some(w.clone()), w.id.clone(), resume(&profile), 2).is_err());
    step(
        &mut w,
        Change::Delivery {
            step: delivery::Step::Blocked {
                reason: "explorer_needs_user".into(),
            },
        },
    );
    let valid = profile.clone();
    profile.account = "test-../../data".into();
    assert!(apply(Some(w.clone()), w.id.clone(), resume(&profile), 2).is_err());
    profile = valid.clone();
    profile.project_id = agent_domain::ProjectId::new();
    assert!(apply(Some(w.clone()), w.id.clone(), resume(&profile), 2).is_err());
    step(&mut w, resume(&valid));
    assert_eq!(w.status, Status::Active);
    assert_eq!(
        w.delivery.as_ref().unwrap().test_profile.as_ref(),
        Some(&valid)
    );
    assert!(apply(Some(w.clone()), w.id.clone(), resume(&valid), 2).is_err());
}

#[test]
fn workflow_mail_routes_peers_and_allows_only_authorized_subtasks() {
    use agent_protocol::workflow::{Directive, MailPurpose, MailStatus, Signal};
    use coordinator::Event;
    let mut p = supervised();
    let mut second = p.nodes[0].clone();
    second.id = "peer".into();
    p.nodes[1].inputs.push(second.id.clone());
    p.nodes.insert(1, second);
    let mut w = start(p);
    step(
        &mut w,
        Change::Delivery {
            step: delivery::Step::Prepared {
                directory: std::env::temp_dir().to_string_lossy().into_owned(),
            },
        },
    );
    launch(&mut w, "a");
    launch(&mut w, "peer");
    let task = w.current("a").unwrap().task_id.clone();
    let question = |w: &mut Workflow, serial, purpose, to| {
        step(
            w,
            Change::Coordination {
                event: Event::Wake {
                    signal: Signal::Question {
                        node: "a".into(),
                        task: task.clone(),
                        serial,
                        text: "help".into(),
                        purpose: Some(purpose),
                        to,
                    },
                },
            },
        );
        step(
            w,
            Change::Coordination {
                event: Event::Lease,
            },
        );
    };
    let decision = |w: &Workflow, messages: serde_json::Value, edits: serde_json::Value| {
        let ticket = w.desk.as_ref().unwrap().pending.as_ref().unwrap().ticket;
        let d: Directive=serde_json::from_value(serde_json::json!({"action":"proceed","summary":"routed","messages":messages,"edits":edits})).unwrap();
        Change::Coordination {
            event: coordinator::checked_decision(w, ticket, Some(d), 2),
        }
    };
    question(&mut w, 1, MailPurpose::Question, Some("peer".into()));
    let route = decision(
        &w,
        serde_json::json!({"a":"relayed","peer":"format?"}),
        serde_json::json!([]),
    );
    step(&mut w, route);
    assert_eq!(w.messages.len(), 2);
    let msg = w.messages[0].clone();
    let send = Change::Receipt {
        id: msg.id,
        status: MailStatus::Mailbox,
    };
    step(&mut w, send.clone());
    assert!(apply(Some(w.clone()), w.id.clone(), send, 2).is_err());
    assert!(
        apply(
            Some(w.clone()),
            w.id.clone(),
            Change::Message {
                id: agent_domain::CommandId::new(),
                task: TaskId::new(),
                node: "peer".into(),
                text: "stale".into()
            },
            2
        )
        .is_err()
    );
    question(&mut w, 2, MailPurpose::Subtask, None);
    let helper = |template: &str| serde_json::json!([{"id":"helper","template":template,"before":"b","inputs":["a"],"instruction":"extra work"}]);
    let messages = serde_json::json!({"a":"requested"});
    let invalid = decision(&w, messages.clone(), helper("unapproved"));
    assert!(matches!(
        invalid,
        Change::Coordination {
            event: Event::RetryConsult
        }
    ));
    let mut spent = w.clone();
    let attempts = spent.attempts.get_mut("a").unwrap();
    let mut prior = attempts[0].clone();
    prior.task_id = TaskId::new();
    prior.phase = Phase::Cancelled;
    attempts[0].number = 2;
    attempts.insert(0, prior);
    assert!(matches!(
        decision(&spent, messages.clone(), helper("peer")),
        Change::Coordination {
            event: Event::RetryConsult
        }
    ));
    let valid = decision(&w, messages, helper("peer"));
    step(&mut w, valid);
    assert_eq!(w.plan.revision, 2);
    assert_eq!(w.plan.nodes[2].id, "helper");
    assert!(w.plan.nodes[3].inputs.contains(&"helper".to_owned()));
    assert_eq!(w.current("a").unwrap().task_id, task);
    question(&mut w, 3, MailPurpose::Subtask, None);
    let decline = decision(
        &w,
        serde_json::json!({"a":"outside scope"}),
        serde_json::json!([]),
    );
    step(&mut w, decline);
    assert_eq!(w.plan.revision, 2);
    assert_eq!(w.messages.last().unwrap().text, "outside scope");
    let id = w.messages.last().unwrap().id.clone();
    step(
        &mut w,
        Change::Receipt {
            id: id.clone(),
            status: MailStatus::Native,
        },
    );
    step(&mut w, Change::CancelRequested);
    assert_eq!(w.messages[0].status, MailStatus::Mailbox);
    assert_eq!(w.messages[1].status, MailStatus::Expired);
    assert_eq!(w.messages.last().unwrap().status, MailStatus::Unconfirmed);
    assert!(
        apply(
            Some(w.clone()),
            w.id.clone(),
            Change::Receipt {
                id,
                status: MailStatus::Accepted
            },
            2
        )
        .is_err()
    );
}

#[test]
fn recurring_inspection_coalesces_offline_slots_and_replays_without_duplicate_claims() {
    let mut p = plan();
    p.nodes.truncate(1);
    p.deliverable = "a".into();
    p.schedule = Some(agent_protocol::workflow::Schedule {
        first_at: "1970-01-01T08:00:00+08:00".into(),
        every_minutes: 1440,
        count: 3,
    });
    let mut w = start(p.clone());
    p.schedule.as_mut().unwrap().first_at = "1970-01-01T00:00:00Z".into();
    assert_eq!(w.clock, start(p.clone()).clock);
    let day = 86_400_000;
    step(&mut w, Change::Paused);
    assert_eq!(schedule::due(&w, day), None);
    step(&mut w, Change::Resumed);
    for i in 1..=3 {
        let now = day * (i + 2) + 1;
        let slot = schedule::due(&w, now).unwrap();
        assert_eq!(slot, now - 1);
        let tick = Change::Tick { slot };
        w = apply(Some(w.clone()), w.id.clone(), tick.clone(), now).unwrap();
        assert!(apply(Some(w.clone()), w.id.clone(), tick, now).is_err());
        assert!(w.current("a").is_none());
        launch(&mut w, "a");
        assert_eq!(schedule::due(&w, now + day), None);
        let done = success(&w, "a");
        step(&mut w, done);
        w = serde_json::from_value(serde_json::to_value(&w).unwrap()).unwrap();
        assert_eq!(w.finished(), i == 3);
        assert_eq!(schedule::due(&w, now), None);
    }
    assert_eq!(w.attempts["a"].len(), 3);
    p.full_access = true;
    assert!(scheduler::validate(&p).is_err());
}

#[test]
fn lead_agent_consumes_reports_extends_research_and_signs_off_once() {
    use agent_protocol::workflow::{Directive, Signal};
    use coordinator::Event;
    let mut p = plan();
    p.supervision = supervised().supervision;
    p.supervision.as_mut().unwrap().max_starts = 6;
    let mut w = start(p);
    let initial = w.desk.as_ref().unwrap().initial_plan_hash.clone().unwrap();
    let wake = |w: &mut Workflow, ids: &[&str]| {
        let tasks = ids
            .iter()
            .map(|id| (id.to_string(), w.current(id).unwrap().task_id.clone()))
            .collect();
        step(
            w,
            Change::Coordination {
                event: Event::Wake {
                    signal: Signal::Reports { tasks },
                },
            },
        );
        let ticket = w.version;
        step(
            w,
            Change::Coordination {
                event: Event::Lease,
            },
        );
        ticket
    };
    let reply = |ticket, edits: serde_json::Value| {
        let decision: Directive = serde_json::from_value(
            serde_json::json!({"action":"proceed","summary":"Evidence reviewed","edits":edits}),
        )
        .unwrap();
        Change::Coordination {
            event: Event::Decide {
                ticket,
                decision,
                message_ids: Default::default(),
            },
        }
    };
    for id in ["a", "b", "c"] {
        launch(&mut w, id);
    }
    for id in ["c", "a", "b"] {
        let done = success(&w, id);
        step(&mut w, done);
    }
    assert_ne!(decide(&w, 1, 1)["judge"], Decision::Claim);
    let first = wake(&mut w, &["a", "b", "c"]);
    let release = reply(first, serde_json::json!([]));
    step(&mut w, release.clone());
    assert!(apply(Some(w.clone()), w.id.clone(), release, 2).is_err());
    launch(&mut w, "judge");
    let done = success(&w, "judge");
    step(&mut w, done);
    assert_eq!(w.status, Status::Active);
    let second = wake(&mut w, &["judge"]);
    let extra = |source| {
        reply(
            second,
            serde_json::json!([{"id":"verify","template":"a","instruction":"Verify the conflicting claims","inputs":[source]}]),
        )
    };
    assert!(apply(Some(w.clone()), w.id.clone(), extra("unknown"), 2).is_err());
    for stop in [Change::Paused, Change::CancelRequested] {
        let mut stopped = w.clone();
        step(&mut stopped, stop);
        assert!(apply(Some(stopped.clone()), stopped.id.clone(), extra("judge"), 2).is_err());
    }
    step(&mut w, extra("judge"));
    assert_eq!(w.plan.nodes[4].executor, w.plan.nodes[0].executor);
    assert_eq!(w.plan.nodes[4].access, Access::ReadOnly);
    assert_eq!(w.plan.revision, 2);
    launch(&mut w, "verify");
    let done = success(&w, "verify");
    step(&mut w, done);
    let last = wake(&mut w, &["verify"]);
    let mut restored: Workflow = serde_json::from_value(serde_json::to_value(&w).unwrap()).unwrap();
    step(&mut restored, reply(last, serde_json::json!([])));
    assert_eq!(restored.status, Status::Completed);
    let desk = restored.desk.unwrap();
    assert_eq!(desk.history.len(), 3);
    assert_eq!(desk.seen.len(), 5);
    assert_eq!(desk.initial_plan_hash, Some(initial));
}

#[test]
fn research_quota_switch_requires_authorized_peer_and_keeps_prior_attempt() {
    use agent_protocol::workflow::Signal;
    use coordinator::Event;
    let mut p = plan();
    p.supervision = supervised().supervision;
    p.supervision.as_mut().unwrap().max_starts = 6;
    let mut w = start(p);
    launch(&mut w, "a");
    let task = w.current("a").unwrap().task_id.clone();
    step(
        &mut w,
        Change::Settled {
            node: "a".into(),
            number: 1,
            source_sequence: Some(1000),
            outcome: Outcome::Quota {
                resets_at_unix: None,
            },
        },
    );
    step(
        &mut w,
        Change::Coordination {
            event: Event::Wake {
                signal: Signal::Failed {
                    node: "a".into(),
                    task,
                    reason: "quota_exhausted".into(),
                },
            },
        },
    );
    let ticket = w.version;
    step(
        &mut w,
        Change::Coordination {
            event: Event::Lease,
        },
    );
    let replace = |template| Change::Coordination {
        event: Event::Decide {
            ticket,
            decision: serde_json::from_value(serde_json::json!({
                "action":"retry","summary":"use alternate",
                "edits":[{"id":"a","template":template,"inputs":[],"instruction":"独立提案"}]
            }))
            .unwrap(),
            message_ids: Default::default(),
        },
    };
    assert!(apply(Some(w.clone()), w.id.clone(), replace("judge"), 2).is_err());
    let mut fixed = w.clone();
    fixed.plan.nodes[0].pinned = true;
    assert!(apply(Some(fixed.clone()), fixed.id.clone(), replace("b"), 2).is_err());
    step(&mut w, replace("b"));
    assert_eq!(w.plan.nodes[0].executor.provider_id.as_str(), "codex");
    assert_eq!(
        w.current("a")
            .unwrap()
            .executor
            .as_ref()
            .unwrap()
            .provider_id
            .as_str(),
        "claude"
    );
    assert_eq!(decide(&w, 3, 3)["a"], Decision::Claim);
    launch(&mut w, "a");
    assert_eq!(w.current("a").unwrap().number, 2);
}

#[test]
fn recovery_persists_and_respects_pause_and_cancellation() {
    let mut w = start(plan());
    step(
        &mut w,
        Change::Deferred {
            reason: "low_disk".into(),
            check: false,
        },
    );
    let mut w: Workflow = serde_json::from_slice(&serde_json::to_vec(&w).unwrap()).unwrap();
    assert_eq!(decide(&w, 6000, 3)["b"], Decision::Backoff(3001));
    assert!(apply(Some(w.clone()), w.id.clone(), Change::Recovered, 2999).is_err());
    step(&mut w, Change::Paused);
    assert!(apply(Some(w.clone()), w.id.clone(), Change::Recovered, 6000).is_err());
    let mut cancelled = w.clone();
    step(&mut cancelled, Change::CancelRequested);
    assert_eq!(cancelled.status, Status::Cancelled);
    assert!(cancelled.recovery.is_none());
    assert!(
        apply(
            Some(cancelled.clone()),
            cancelled.id.clone(),
            Change::Recovered,
            6000
        )
        .is_err()
    );
    step(&mut w, Change::Resumed);
    let w = apply(Some(w.clone()), w.id.clone(), Change::Recovered, 6000).unwrap();
    assert_eq!(decide(&w, 6000, 3)["b"], Decision::Claim);
}

#[test]
fn recovery_classifies_environment_and_caps_baseline_retries() {
    use delivery::Step;
    assert_eq!(
        recovery::environment_error("permission denied; No space left on device (os error 28)"),
        Some("disk_full")
    );
    assert_eq!(
        recovery::environment_error("npm ERR! EAI_AGAIN"),
        Some("dependency_network")
    );
    assert_eq!(
        recovery::environment_error("fatal: Permission denied"),
        Some("workspace_permission_denied")
    );
    assert_eq!(
        recovery::environment_error("assertion failed: expected true"),
        None
    );
    let mut p = supervised();
    p.supervision = None;
    p.delivery
        .as_mut()
        .unwrap()
        .checks
        .push(agent_protocol::workflow::Check::Acceptance);
    let mut w = start(p);
    step(
        &mut w,
        Change::Delivery {
            step: Step::Prepared {
                directory: std::env::temp_dir().to_string_lossy().into_owned(),
            },
        },
    );
    for attempt in 1..=3 {
        step(
            &mut w,
            Change::Delivery {
                step: Step::Checking,
            },
        );
        let event = recovery::delivery_change(
            &w,
            Step::Blocked {
                reason: "dependency_network".into(),
            },
        );
        step(&mut w, event);
        assert!(!w.delivery.as_ref().unwrap().checking);
        assert!(w.delivery.as_ref().unwrap().checks.is_empty() && w.attempts.is_empty());
        if attempt <= 2 {
            let wait = w.recovery.as_ref().unwrap();
            assert_eq!(wait.count, attempt);
            let at = wait.retry_at.unwrap();
            w = apply(Some(w.clone()), w.id.clone(), Change::Recovered, at).unwrap();
        }
    }
    assert_eq!(w.status, Status::NeedsAttention);
    assert_eq!(
        w.delivery.unwrap().issue.as_deref(),
        Some("dependency_network")
    );
}

#[test]
fn recovery_only_retries_terminal_transients_within_budget() {
    let mut p = plan();
    p.max_attempts = 5;
    let mut w = start(p);
    for number in 1..=3 {
        w = apply(Some(w.clone()), w.id.clone(), claim(&w, "b"), 9000).unwrap();
        bind_claim(&mut w, "b");
        let mut event = success(&w, "b");
        let Change::Settled { outcome, .. } = &mut event else {
            unreachable!()
        };
        *outcome = Outcome::Transient {
            reason: "agent_connection_failed".into(),
        };
        step(&mut w, event);
        if number < 3 {
            assert_eq!(
                decide(&w, 1, 3)["b"],
                Decision::Backoff(if number == 1 { 2001 } else { 8001 })
            );
            assert_eq!(decide(&w, 9000, 3)["b"], Decision::Claim);
        }
    }
    assert_eq!(w.status, Status::NeedsAttention);
    assert_eq!(decide(&w, 10000, 3)["b"], Decision::NeedsAttention);
}

#[test]
fn continue_is_explicit_and_only_releases_cancelled_attempts() {
    let mut p = plan();
    p.max_attempts = 1;
    let mut w = start(p);
    launch(&mut w, "a");
    let event = success(&w, "a");
    step(&mut w, event);
    let done = w.attempts["a"].clone();
    launch(&mut w, "b");
    step(&mut w, Change::CancelRequested);
    assert!(apply(Some(w.clone()), w.id.clone(), Change::Continued, 2).is_err());
    let sequence = w.version * 10 + 1;
    step(
        &mut w,
        Change::Settled {
            node: "b".into(),
            number: 1,
            source_sequence: Some(sequence),
            outcome: Outcome::Cancelled,
        },
    );
    assert_eq!(w.status, Status::Cancelled);
    assert!(apply(Some(w.clone()), w.id.clone(), Change::Resumed, 2).is_err());
    step(&mut w, Change::Continued);
    assert_eq!(w.attempts["a"], done);
    assert_eq!(w.status, Status::Active);
    assert_eq!(w.starts_used(), 1);
    assert_eq!(decide(&w, 10, 3)["b"], Decision::Claim);
    assert!(w.current("b").is_none());
    launch(&mut w, "b");
    assert_eq!(w.current("b").unwrap().number, 2);
    assert_eq!(
        retry_source(&w, &w.plan.nodes[1], w.current("b").unwrap()),
        Some(&w.attempts["b"][0])
    );
    assert_eq!(w.attempts["a"], done);
}

#[test]
fn manual_retry_after_driver_discovery_failure_does_not_reset_automatic_budget() {
    let mut p = plan();
    p.max_attempts = 1;
    let mut w = start(p);
    let first = claim(&w, "a");
    step(&mut w, first);
    for number in 1..=2 {
        step(
            &mut w,
            Change::Settled {
                node: "a".into(),
                number,
                source_sequence: None,
                outcome: Outcome::Refused {
                    reason: "executor_unavailable".into(),
                },
            },
        );
        assert_eq!(w.status, Status::NeedsAttention);
        let mut retry = claim(&w, "a");
        assert!(apply(Some(w.clone()), w.id.clone(), retry.clone(), 2).is_err());
        if number == 1 {
            if let Change::Claimed { manual, .. } = &mut retry {
                *manual = true;
            }
            step(&mut w, retry);
            assert_eq!(w.status, Status::Active);
        }
    }
}

#[test]
fn manual_retry_answers_only_its_own_failure_question() {
    use agent_protocol::workflow::Signal;
    use coordinator::Event;
    let mut w = start(supervised());
    step(
        &mut w,
        Change::Delivery {
            step: delivery::Step::Prepared {
                directory: std::env::temp_dir().to_string_lossy().into_owned(),
            },
        },
    );
    let first = claim(&w, "a");
    step(&mut w, first);
    let task = w.current("a").unwrap().task_id.clone();
    let reason = "dispatch_not_accepted".to_owned();
    step(
        &mut w,
        Change::Settled {
            node: "a".into(),
            number: 1,
            source_sequence: None,
            outcome: Outcome::Failed {
                reason: reason.clone(),
            },
        },
    );
    step(
        &mut w,
        Change::Coordination {
            event: Event::Wake {
                signal: Signal::Failed {
                    node: "a".into(),
                    task,
                    reason,
                },
            },
        },
    );
    let ticket = w.version;
    step(
        &mut w,
        Change::Coordination {
            event: Event::Lease,
        },
    );
    let mut retry = claim(&w, "a");
    if let Change::Claimed { manual, .. } = &mut retry {
        *manual = true;
    }
    assert!(apply(Some(w.clone()), w.id.clone(), retry.clone(), 2).is_err());
    let decision = serde_json::from_value(
        serde_json::json!({"action":"ask_user","summary":"Retry this worker?"}),
    )
    .unwrap();
    step(
        &mut w,
        Change::Coordination {
            event: Event::Decide {
                ticket,
                decision,
                message_ids: Default::default(),
            },
        },
    );
    assert!(coordinator::held(&w));
    let mut unrelated = w.clone();
    unrelated.desk.as_mut().unwrap().attention = Some("coordination_budget".into());
    assert!(apply(Some(unrelated), w.id.clone(), retry.clone(), 2).is_err());
    let next = apply(Some(w.clone()), w.id.clone(), retry.clone(), 1_000_000).unwrap();
    assert_eq!(next.status, Status::Active);
    assert!(!coordinator::held(&next));
    assert_eq!(next.current("a").unwrap().number, 2);
    assert_eq!(
        next.desk.as_ref().unwrap().history,
        w.desk.as_ref().unwrap().history
    );
    assert!(next.desk.as_ref().unwrap().deadline > 1_000_000);
    assert!(apply(Some(next), w.id, retry, 1_000_001).is_err());
}

#[test]
fn launch_failures_do_not_exhaust_bound_worker_retries() {
    let mut p = plan();
    p.max_attempts = 2;
    let mut w = start(p);
    let first = claim(&w, "a");
    step(&mut w, first);
    step(
        &mut w,
        Change::Settled {
            node: "a".into(),
            number: 1,
            source_sequence: None,
            outcome: Outcome::Refused {
                reason: "executor_unavailable".into(),
            },
        },
    );
    let mut retry = claim(&w, "a");
    if let Change::Claimed { manual, .. } = &mut retry {
        *manual = true;
    }
    step(&mut w, retry);
    bind_claim(&mut w, "a");
    let seq = w.version * 10 + 1;
    step(
        &mut w,
        Change::Settled {
            node: "a".into(),
            number: 2,
            source_sequence: Some(seq),
            outcome: Outcome::Transient {
                reason: "agent_connection_failed".into(),
            },
        },
    );
    assert_eq!(w.failures("a", true), 1);
    assert_eq!(w.failures("a", false), 1);
    assert!(w.retry_available("a"));
    assert_eq!(w.starts_used(), 2);
}

#[test]
fn recheck_preserves_integrated_work_and_only_extends_current_round() {
    let mut w = start(supervised());
    step(
        &mut w,
        Change::Delivery {
            step: delivery::Step::Prepared {
                directory: std::env::temp_dir().to_string_lossy().into_owned(),
            },
        },
    );
    launch(&mut w, "a");
    let done = success(&w, "a");
    step(&mut w, done);
    let history = w.attempts.clone();
    let d = w.delivery.as_mut().unwrap();
    d.round = 2;
    d.head = "c".repeat(40);
    step(
        &mut w,
        Change::Delivery {
            step: delivery::Step::Blocked {
                reason: "rework_limit".into(),
            },
        },
    );
    assert_eq!(w.status, Status::NeedsAttention);
    step(
        &mut w,
        Change::Coordination {
            event: coordinator::Event::Recheck,
        },
    );
    assert_eq!(w.status, Status::Active);
    assert_eq!(w.extended_round, Some(2));
    assert_eq!(w.attempts, history);
    assert_eq!(w.delivery.as_ref().unwrap().head, "c".repeat(40));
    assert!(
        apply(
            Some(w.clone()),
            w.id.clone(),
            Change::Coordination {
                event: coordinator::Event::Recheck
            },
            5
        )
        .is_err()
    );
}

#[test]
fn downstream_inputs_forward_once_without_consulting_the_lead() {
    let mut p = plan();
    p.supervision = supervised().supervision;
    p.supervision.as_mut().unwrap().max_starts = 6;
    let mut w = start(p);
    for id in ["a", "b", "c"] {
        launch(&mut w, id);
    }
    let forward = |w: &Workflow, id: &str| Change::Coordination {
        event: coordinator::Event::Forward {
            tasks: [(id.to_owned(), w.current(id).unwrap().task_id.clone())].into(),
        },
    };
    for id in ["a", "b", "c"] {
        assert!(apply(Some(w.clone()), w.id.clone(), forward(&w, id), 1).is_err());
        let done = success(&w, id);
        step(&mut w, done);
        let event = forward(&w, id);
        step(&mut w, event);
        assert!(apply(Some(w.clone()), w.id.clone(), forward(&w, id), 1).is_err());
    }
    assert!(w.desk.as_ref().unwrap().history.is_empty());
    launch(&mut w, "judge");
    let done = success(&w, "judge");
    step(&mut w, done);
    assert!(apply(Some(w.clone()), w.id.clone(), forward(&w, "judge"), 1).is_err());
}
#[test]
fn continuation_requires_unchanged_identity_permissions_and_project() {
    let mut p = plan();
    p.nodes.truncate(1);
    p.deliverable = "a".into();
    let mut w = start(p.clone());
    launch(&mut w, "a");
    let done = success(&w, "a");
    step(&mut w, done);
    let eligible = |next: &Plan| can_continue(&w, &w.plan.nodes[0], w.current("a").unwrap(), next);
    assert!(eligible(&p));
    p.full_access = true;
    assert!(!eligible(&p));
    p = w.plan.clone();
    p.project_version += 1;
    assert!(!eligible(&p));
    p = w.plan.clone();
    p.nodes[0].model = Some("changed".into());
    assert!(!eligible(&p));
}
