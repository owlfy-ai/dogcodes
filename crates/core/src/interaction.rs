//! Shared native interaction contract. The ordinary task log and live Bot
//! preview own different lifetimes, but never invent provider choices.
use crate::{CoreError, DriverEvent, PendingApproval, SessionHandle};
use agent_domain::{QuestionAnswer, TurnId};
use driver_api::{AgentDriver, DriverError};
use tokio::sync::{mpsc, oneshot};

pub(crate) fn validate(
    approval: &PendingApproval,
    option: &str,
    answer: Option<&QuestionAnswer>,
) -> Result<(), CoreError> {
    if let Some(form) = &approval.question {
        let answer = answer
            .ok_or_else(|| CoreError::InvalidArgument("question answer is required".into()))?;
        form.validate(answer).map_err(CoreError::InvalidArgument)?;
    } else if answer.is_some() {
        return Err(CoreError::InvalidArgument(
            "an approval cannot accept a question answer".into(),
        ));
    } else if !approval.options.iter().any(|o| o.option_id == option) {
        return Err(CoreError::InvalidArgument(
            "optionId must be one of the vendor-provided options".into(),
        ));
    }
    Ok(())
}

pub(crate) async fn deliver(
    driver: &dyn AgentDriver,
    handle: &SessionHandle,
    id: &str,
    option: &str,
    answer: Option<QuestionAnswer>,
) -> Result<(), DriverError> {
    if let Some(answer) = answer {
        driver.respond_to_question(handle, id, answer).await
    } else {
        driver.respond_to_interaction(handle, id, option).await
    }
}

pub(crate) const STOPPED: &str = "direct_bot_stopped";

pub(crate) struct Control {
    pub turn: TurnId,
    pub decision: Option<Decision>,
    pub receipt: oneshot::Sender<bool>,
}
pub(crate) struct Decision {
    pub id: String,
    pub sequence: u64,
    pub option: String,
    pub answer: Option<QuestionAnswer>,
}

pub(crate) struct Live {
    pub turn: TurnId,
    pub pending: Vec<PendingApproval>,
    pub tx: mpsc::Sender<Control>,
    sequence: u64,
}
impl Live {
    pub fn new() -> (Self, mpsc::Receiver<Control>) {
        let (tx, rx) = mpsc::channel(8);
        (
            Self {
                turn: TurnId::new(),
                pending: vec![],
                tx,
                sequence: 0,
            },
            rx,
        )
    }
    pub fn observe(&mut self, event: &DriverEvent) -> Result<bool, String> {
        let (id, tool, summary, options, question) = match event {
            DriverEvent::ApprovalRequested {
                native_request_id,
                tool_name,
                command_summary,
                options,
            } => {
                let options = serde_json::from_value(serde_json::json!(options))
                    .map_err(|_| "invalid approval options")?;
                (
                    native_request_id,
                    tool_name.clone(),
                    crate::approval_details::summary(command_summary),
                    options,
                    None,
                )
            }
            DriverEvent::QuestionRequested {
                native_request_id,
                form,
            } => (
                native_request_id,
                "user_question".into(),
                form.title.clone(),
                vec![],
                Some(form.clone()),
            ),
            DriverEvent::ApprovalClosed { native_request_id }
            | DriverEvent::QuestionClosed { native_request_id } => {
                self.pending.retain(|p| p.approval_id != *native_request_id);
                return Ok(true);
            }
            _ => return Ok(false),
        };
        self.sequence += 1;
        self.pending.retain(|p| p.approval_id != *id);
        self.pending.push(PendingApproval {
            approval_id: id.clone(),
            turn_id: self.turn.clone(),
            tool_name: tool,
            command_summary: summary,
            options,
            question,
            requested_at_sequence: self.sequence,
        });
        Ok(true)
    }
    pub fn take(&mut self, decision: &Decision) -> Option<PendingApproval> {
        let i = self.pending.iter().position(|a| {
            a.approval_id == decision.id && a.requested_at_sequence == decision.sequence
        })?;
        validate(&self.pending[i], &decision.option, decision.answer.as_ref()).ok()?;
        Some(self.pending.remove(i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn decision(sequence: u64) -> Decision {
        Decision {
            id: "id".into(),
            sequence,
            option: "once".into(),
            answer: None,
        }
    }
    #[test]
    fn vendor_ids_are_scoped_and_single_use() {
        let (mut live, _rx) = Live::new();
        let request = DriverEvent::ApprovalRequested {
            native_request_id: "id".into(),
            tool_name: "shell".into(),
            command_summary: "echo test".into(),
            options: vec![driver_api::ApprovalOption {
                option_id: "once".into(),
                label: "Allow".into(),
                semantic_role: driver_api::ApprovalSemanticRole::ApproveOnce,
            }],
        };
        live.observe(&request).unwrap();
        assert_eq!(live.pending[0].options[0].semantic_role, "approve_once");
        live.observe(&DriverEvent::ApprovalClosed {
            native_request_id: "id".into(),
        })
        .unwrap();
        assert!(live.pending.is_empty());
        live.observe(&request).unwrap();
        assert!(live.take(&decision(1)).is_none());
        assert!(
            live.take(&Decision {
                option: "always".into(),
                ..decision(2)
            })
            .is_none()
        );
        assert!(live.take(&decision(2)).is_some());
        assert!(live.take(&decision(2)).is_none());
    }
    #[test]
    fn unanswered_questions_require_valid_input() {
        let (mut live, _rx) = Live::new();
        live.observe(&DriverEvent::QuestionRequested{native_request_id:"id".into(),form:agent_domain::QuestionForm{
            title:"Choice".into(),schema:json!({"type":"object","required":["name"],"properties":{"name":{"type":"string"}}})
        }}).unwrap();
        assert!(live.take(&decision(1)).is_none());
        let mut d = decision(1);
        d.option.clear();
        d.answer = Some(QuestionAnswer {
            cancelled: false,
            values: json!({}),
        });
        assert!(live.take(&d).is_none());
        d.answer.as_mut().unwrap().values = json!({"name":"test"});
        assert!(live.take(&d).is_some());
    }
}
