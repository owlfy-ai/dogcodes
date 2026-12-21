//! Desktop-only discovery. The coordinator sees ephemeral handles, never a
//! peer key, pairing revision, local path, credential or connection address.
use crate::Core;
use serde_json::{Value, json};
use std::sync::{Arc, PoisonError};

#[derive(Clone)]
pub struct Destination {
    pub peer: String,
    pub revision: String,
    pub computer: String,
    pub project: String,
    pub version: u64,
    pub name: String,
    pub environment: String,
}
#[async_trait::async_trait]
pub trait Directory: Send + Sync {
    async fn projects(&self) -> Vec<Destination>;
    async fn agents(&self, destination: &Destination) -> Vec<(String, Value)>;
}
impl Core {
    pub fn attach_computers(&self, directory: Arc<dyn Directory>) {
        *self
            .computers
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Some(Arc::downgrade(&directory));
    }
    pub(crate) fn computers(&self) -> Option<Arc<dyn Directory>> {
        self.computers.read().ok()?.as_ref()?.upgrade()
    }
}
#[derive(Default)]
pub(crate) struct Choices {
    projects: std::collections::BTreeMap<String, Destination>,
    agents: std::collections::BTreeSet<(String, String)>,
}
impl Choices {
    pub async fn list(&mut self, directory: &dyn Directory) -> Value {
        self.projects.clear();
        self.agents.clear();
        let mut list = vec![];
        for (i, p) in directory.projects().await.into_iter().take(256).enumerate() {
            let handle = format!("remote{}", i + 1);
            list.push(json!({"destination":handle,"computer":p.computer,"project":p.name,"environment":p.environment}));
            self.projects.insert(handle, p);
        }
        json!(list)
    }
    pub async fn agents(&mut self, directory: &dyn Directory, handle: String) -> Value {
        let Some(project) = self.projects.get(&handle) else {
            return json!({"error":"unknown_destination"});
        };
        self.agents.retain(|(h, _)| h != &handle);
        let mut list = vec![];
        for (provider, quota) in directory.agents(project).await {
            list.push(json!({"agent":provider,"usage":quota}));
            self.agents.insert((handle.clone(), provider));
        }
        json!(list)
    }
    // No execution here. Confirmation sends the exact proposal through the
    // same revision-bound, idempotent operation as a desktop project mention.
    pub fn proposal(&self, handle: String, agent: String, prompt: String) -> Option<Value> {
        let p = self.projects.get(&handle)?;
        if prompt.trim().is_empty()
            || prompt.len() > 12000
            || !self.agents.contains(&(handle, agent.clone()))
        {
            return None;
        }
        Some(json!({"remoteTask":{
            "key":p.peer,"revision":p.revision,"operation":uuid::Uuid::new_v4().to_string(),
            "target":{"kind":"project","id":p.project,"version":p.version},
            "computer":p.computer,"project":p.name,"environment":p.environment,"provider":agent,"prompt":prompt
        }}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Office;
    #[async_trait::async_trait]
    impl Directory for Office {
        async fn projects(&self) -> Vec<Destination> {
            vec![Destination {
                peer: "private-pin".into(),
                revision: "pair-version".into(),
                computer: "Office".into(),
                project: "project-id".into(),
                version: 4,
                name: "Demo".into(),
                environment: "Windows".into(),
            }]
        }
        async fn agents(&self, _: &Destination) -> Vec<(String, Value)> {
            vec![("codex".into(), json!([{"minutes":300,"usedPercent":45}]))]
        }
    }
    #[tokio::test]
    async fn task_must_reference_a_checked_agent_on_this_turn() {
        let mut choices = Choices::default();
        let list = choices.list(&Office).await;
        assert!(!list.to_string().contains("private-pin"));
        let proposal = |c: &Choices| c.proposal("remote1".into(), "codex".into(), "check".into());
        assert!(proposal(&choices).is_none());
        let agents = choices.agents(&Office, "remote1".into()).await;
        assert_eq!(agents[0]["usage"][0]["usedPercent"], 45);
        assert!(
            choices
                .proposal("remote1".into(), "other".into(), "check".into())
                .is_none()
        );
        let result = proposal(&choices).unwrap();
        assert_eq!(result["remoteTask"]["revision"], "pair-version");
        assert_eq!(result["remoteTask"]["target"]["version"], 4);
        choices.list(&Office).await;
        assert!(proposal(&choices).is_none());
    }
}
