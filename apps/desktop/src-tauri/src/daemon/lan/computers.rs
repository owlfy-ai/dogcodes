//! A bot can inspect peers only through the same authorized catalog and
//! quota reads as the desktop. Do not expose filesystem roots or accounts.
use super::{Call, Shared, Value, json};
use agent_core::paired_computers::{Destination, Directory};
use futures_util::{StreamExt, stream};
use std::time::Duration;
use tokio::time::timeout;

impl Shared {
    async fn computer_call(&self, call: Call) -> Option<Value> {
        let control = self.control.upgrade()?;
        timeout(
            Duration::from_secs(12),
            Box::pin(control.lan.execute(&self.core, call)),
        )
        .await
        .ok()?
        .ok()
    }
    async fn computer_projects(&self, key: String, revision: String) -> Vec<Destination> {
        let mut projects = vec![];
        let mut offset = 0;
        loop {
            let Some(reply) = self
                .computer_call(Call::Catalog {
                    key: key.clone(),
                    offset,
                })
                .await
            else {
                return vec![];
            };
            let page = &reply["Catalog"];
            let Some(items) = page["projects"].as_array() else {
                return vec![];
            };
            for item in items {
                let (Some(id), Some(name), Some(version), Some(computer)) = (
                    item["id"].as_str(),
                    item["name"].as_str(),
                    item["version"].as_u64(),
                    page["name"].as_str(),
                ) else {
                    continue;
                };
                let environment = if let Some(target) = item["target"].as_str() {
                    format!(
                        "SSH · {}",
                        page["targets"][target].as_str().unwrap_or("remote")
                    )
                } else {
                    page["environment"].as_str().unwrap_or("unknown").to_owned()
                };
                projects.push(Destination {
                    peer: key.clone(),
                    revision: revision.clone(),
                    computer: computer.into(),
                    project: id.into(),
                    version,
                    name: name.into(),
                    environment,
                });
            }
            if page["next"].as_u64() != Some(offset as u64 + 64) || offset >= 192 {
                break;
            }
            offset += 64;
        }
        if !self.current(&key, &revision).await {
            return vec![];
        }
        projects
    }
    async fn current(&self, key: &str, revision: &str) -> bool {
        let state = self.state.lock().await;
        !state.config.disabled
            && state
                .config
                .links
                .get(key)
                .is_some_and(|l| l.id == revision)
    }
}
#[async_trait::async_trait]
impl Directory for Shared {
    async fn projects(&self) -> Vec<Destination> {
        let links = self.state.lock().await.config.links.clone();
        let mut groups = stream::iter(links)
            .map(|(key, link)| self.computer_projects(key, link.id))
            .buffer_unordered(4);
        let mut all = Vec::new();
        while let Some(mut result) = groups.next().await {
            all.append(&mut result);
        }
        all.sort_by(|a, b| (&a.computer, &a.peer, &a.name).cmp(&(&b.computer, &b.peer, &b.name)));
        all
    }
    async fn agents(&self, d: &Destination) -> Vec<(String, Value)> {
        if !self.current(&d.peer, &d.revision).await {
            return vec![];
        }
        let Some(reply) = self
            .computer_call(Call::Read {
                key: d.peer.clone(),
                project: d.project.clone(),
            })
            .await
        else {
            return vec![];
        };
        let Ok(agents) = serde_json::from_value::<Vec<String>>(reply["Project"]["agents"].clone())
        else {
            return vec![];
        };
        let result=stream::iter(agents.into_iter().take(32)).map(|provider|async move{
            let quota=timeout(Duration::from_secs(4),self.computer_call(Call::Quota{key:d.peer.clone(),project:d.project.clone(),task:None,provider:provider.clone()})).await.ok().flatten().unwrap_or_default();
            let q=&quota["Quota"];
            let now=u64::try_from(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis()).unwrap_or(u64::MAX);
            let usage=if q["staleAfterUnixMs"].as_u64().is_some_and(|expiry|expiry>now){
                json!(q["windows"].as_array().into_iter().flatten().take(8).map(|w|json!({"minutes":w["windowMinutes"].as_u64(),"usedPercent":w["usedPercent"].as_f64(),"model":w["scope"].as_str()})).collect::<Vec<_>>())
            }else{Value::Null};
            (provider,usage)
        }).buffered(4).collect().await;
        if self.current(&d.peer, &d.revision).await {
            result
        } else {
            vec![]
        }
    }
}
