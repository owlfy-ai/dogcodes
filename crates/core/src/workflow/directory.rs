//! Shared, per-request agent inventory. Only public labels and opaque keys
//! leave Core. A selection must still pass live admission before dispatch.
use super::project::BotProject;
use crate::{Core, CoreError};
use agent_domain::ExecutorRef;
use driver_api::ModelCatalog;
use futures::future::join_all;
use serde::Serialize;
use std::{collections::BTreeMap, sync::LazyLock, time::Duration};

#[derive(Serialize)]
pub(super) struct AgentEntry {
    pub key: String,
    pub provider: String,
    pub names: Vec<String>,
    pub projects: Vec<String>,
    pub devices: std::collections::BTreeSet<agent_protocol::workflow::Device>,
    #[serde(skip)]
    pub executor: ExecutorRef,
    #[serde(skip)]
    pub catalog: Option<ModelCatalog>,
}

// Load canonical display names from the same manifests as desktop discovery.
// Spoken names are extra vocabulary, never patterns applied to a request.
static BRANDS: LazyLock<BTreeMap<String, String>> = LazyLock::new(|| {
    agent_registry::BUILTIN_MANIFESTS
        .iter()
        .filter_map(|source| agent_registry::ProviderManifest::parse_toml(source).ok())
        .map(|m| (m.id.to_string(), m.display_name))
        .collect()
});

fn names(provider: &str) -> Vec<String> {
    let mut terms = vec![
        BRANDS
            .get(provider)
            .cloned()
            .unwrap_or_else(|| provider.to_owned()),
    ];
    let aliases: &[&str] = match provider {
        "claude-code" => &["Claude"],
        "codex" => &["ChatGPT", "GPT"],
        "antigravity" => &["Gemini"],
        "kimi" => &["Kimi"],
        "grok" => &["Grok"],
        "deepseek-harness" => &["DeepSeek"],
        "minimax-code" => &["MiniMax"],
        "muse" => &["Muse", "Meta Muse"],
        _ => &[],
    };
    terms.extend(aliases.iter().map(|s| (*s).to_owned()));
    terms
}

impl Core {
    pub(super) async fn bot_agents(
        &self,
        projects: &[BotProject],
    ) -> Result<Vec<AgentEntry>, CoreError> {
        let candidates = self.available_execution_candidates().await?;
        let installations = self.repository.installations().await?;
        let mut agents = vec![];
        for executor in candidates {
            let Some(installation) = installations.iter().find(|i| {
                Some(i.installation_id.as_str()) == executor.installation_id.as_deref()
                    && i.provider_id == executor.provider_id.as_str()
            }) else {
                continue;
            };
            let provider = executor.provider_id.to_string();
            agents.push(AgentEntry {
                key: format!("a{}", agents.len() + 1),
                names: names(&provider),
                devices: self.workflow_device_support(&executor).await,
                provider,
                projects: projects
                    .iter()
                    .filter(|p| p.target == installation.target_id)
                    .map(|p| p.key.clone())
                    .collect(),
                executor,
                catalog: None,
            });
        }
        Ok(agents)
    }

    pub(super) async fn bot_models(&self, agent: &AgentEntry) -> Option<ModelCatalog> {
        let mut catalog = tokio::time::timeout(
            Duration::from_secs(8),
            self.cached_model_catalog(&agent.executor, None, None, false),
        )
        .await
        .ok()?
        .ok()?;
        catalog.models.retain(|m| {
            m.unavailable_reason.is_none()
                && [&m.id, &m.label].iter().all(|s| {
                    !s.starts_with(['/', '~', '\\'])
                        && !s.contains(":\\")
                        && s.len() <= 256
                        && !s.chars().any(char::is_control)
                        && self.redactor.redact(s).finding_count() == 0
                })
        });
        catalog.default_model = catalog
            .default_model
            .filter(|id| catalog.models.iter().any(|m| m.id == *id));
        Some(catalog)
    }

    /// Refresh on every recording. Slow or unavailable providers must not
    /// prevent the rest of the local vocabulary from reaching the recognizer.
    pub(super) async fn voice_vocabulary(&self, owner: Option<&str>) -> Vec<String> {
        let projects = self.bot_projects(None, owner).await.unwrap_or_default();
        let agents = self.bot_agents(&projects).await.unwrap_or_default();
        let catalogs = join_all(agents.iter().map(|agent| {
            tokio::time::timeout(Duration::from_millis(1500), self.bot_models(agent))
        }))
        .await;
        let mut providers: Vec<_> = agents.iter().map(|a| a.provider.clone()).collect();
        // An enabled product can be offline when recording. Keep its name
        // recognizable without probing disabled installations or their models.
        if let Ok(settings) = self.agent_preferences().await {
            for id in BRANDS.keys() {
                if !settings.preferences.disabled.contains(id) && !providers.contains(id) {
                    providers.push(id.clone());
                }
            }
        }
        let mut groups = vec![
            providers
                .iter()
                .flat_map(|id| names(id))
                .collect::<Vec<_>>(),
            projects
                .iter()
                .flat_map(|p| p.names.iter().cloned())
                .collect(),
        ];
        let mut ids = Vec::new();
        let mut labels = Vec::new();
        let mut model_groups = Vec::new();
        for catalog in catalogs
            .into_iter()
            .filter_map(|result| result.ok().flatten())
        {
            let mut provider_labels = Vec::new();
            for model in catalog.models {
                provider_labels.push(model.label);
                ids.push(model.id);
            }
            model_groups.push(provider_labels);
        }
        for row in 0..model_groups.iter().map(Vec::len).max().unwrap_or(0) {
            labels.extend(model_groups.iter().filter_map(|g| g.get(row).cloned()));
        }
        groups.push(labels);
        // Interleave catalogues so a single long one cannot starve all others.
        let mut words = vec![];
        for row in 0..groups.iter().map(Vec::len).max().unwrap_or(0) {
            words.extend(groups.iter().filter_map(|g| g.get(row).cloned()));
        }
        words.extend(ids);
        words
    }
}
