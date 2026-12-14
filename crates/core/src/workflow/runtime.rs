//! One binding per user request, independent of the worker agent selection.
use super::{BotProfile, invalid};
use crate::{
    Core, CoreError,
    commit_summary::{TextPurpose, run_text_session},
};
use agent_domain::ExecutorRef;
use std::sync::Arc;

pub(super) struct OrchestratorRuntime {
    pub executor: ExecutorRef,
    model: Option<String>,
    thinking: Option<String>,
    driver: Arc<dyn driver_api::AgentDriver>,
}

impl Core {
    pub(super) async fn orchestrator_candidates(&self) -> Result<Vec<ExecutorRef>, CoreError> {
        let mut rows = vec![];
        for ex in self.available_execution_candidates().await? {
            if let Ok(a) = self.admit_execution(&ex).await
                && a.execution().driver.supports_orchestrator()
            {
                rows.push(ex);
            }
        }
        Ok(rows)
    }
}

/// Preserve the previous default for existing profiles. Never guess between
/// accounts for the same installation family.
pub(super) fn automatic(rows: &[ExecutorRef]) -> Option<&ExecutorRef> {
    let first = rows
        .iter()
        .find(|e| e.provider_id.as_str() == "claude-code")
        .or_else(|| rows.first())?;
    (rows
        .iter()
        .filter(|e| e.provider_id == first.provider_id)
        .count()
        == 1)
        .then_some(first)
}

impl OrchestratorRuntime {
    pub async fn resolve(core: &Core, profile: &BotProfile) -> Result<Self, CoreError> {
        let executor = match &profile.executor {
            Some(ex) => ex.clone(),
            None => automatic(&core.orchestrator_candidates().await?)
                .cloned()
                .ok_or_else(|| invalid("choose an orchestrator installation"))?,
        };
        let driver = core.admit_execution(&executor).await?.execution().driver;
        if !driver.supports_orchestrator() {
            return Err(invalid("isolated orchestrator unavailable"));
        }
        if let Some(id) = &profile.model {
            let catalog = core
                .cached_model_catalog(&executor, Some(id), None, false)
                .await?;
            if !catalog.models.iter().any(|m| {
                &m.id == id
                    && m.unavailable_reason.is_none()
                    && profile
                        .thinking
                        .as_ref()
                        .is_none_or(|v| m.thinking_options.iter().any(|e| &e.id == v))
            }) {
                return Err(invalid("orchestrator model or effort unavailable"));
            }
        }
        Ok(Self {
            executor,
            driver,
            model: profile.model.clone(),
            thinking: profile.thinking.clone(),
        })
    }

    pub async fn invoke(
        &self,
        core: &Core,
        prompt: String,
        system: String,
    ) -> Result<String, CoreError> {
        let execution = core.admit_execution(&self.executor).await?.execution();
        if !Arc::ptr_eq(&execution.driver, &self.driver) {
            return Err(invalid("orchestrator installation changed"));
        }
        run_text_session(
            execution.driver,
            prompt,
            self.model.as_deref(),
            Some(execution.auxiliary_activity.lease(None)),
            TextPurpose::Bot {
                system,
                thinking: self.thinking.clone(),
            },
        )
        .await
        .map_err(CoreError::CapabilityUnavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_preserves_claude_and_never_guesses_between_accounts() {
        let ex = |name: &str, account: &str| ExecutorRef {
            provider_id: agent_domain::ProviderId::parse(name).unwrap(),
            installation_id: None,
            account_id: Some(account.into()),
        };
        let rows = [
            ex("codex", "one"),
            ex("claude-code", "two"),
            ex("claude-code", "three"),
        ];
        assert_eq!(automatic(&[]), None);
        assert_eq!(automatic(&rows[..1]), Some(&rows[0]));
        assert_eq!(automatic(&rows[..2]), Some(&rows[1]));
        assert_eq!(automatic(&rows), None);
        let mut old = serde_json::to_value(BotProfile::default()).unwrap();
        old.as_object_mut().unwrap().remove("thinking");
        assert!(
            serde_json::from_value::<BotProfile>(old)
                .unwrap()
                .thinking
                .is_none()
        );
    }
}
