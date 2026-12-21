//! Opt-in two-device acceptance. Only open a new client connection. Never
//! start discovery, pair, change grants, submit a turn or output user data.
use super::super::{Config, Reply, Request, system_vault};
use super::*;
use serde_json::json;
use std::path::PathBuf;

async fn read(channel: &mut Channel, request: Request) -> Result<Reply> {
    send(channel, &request).await?;
    let (id, data) = wire::read_packet(&mut channel.0, &channel.1, wire::MAX_REPLY).await?;
    if id != 0 {
        return Err(Error::Invalid);
    }
    serde_json::from_slice(&data).map_err(|_| Error::Invalid)
}

fn paired() -> Result<(Identity, String, Link)> {
    let dir = std::env::var_os("DOGCODES_WAN_PAIRED_DIR").ok_or(Error::Invalid)?;
    let pin = std::env::var("DOGCODES_WAN_PEER").map_err(|_| Error::Invalid)?;
    if pin.len() < 12 || !pin.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(Error::Invalid);
    }
    let bytes = std::fs::read(PathBuf::from(dir).join("peers.json"))?;
    let config: Config = serde_json::from_slice(&bytes).map_err(|_| Error::Storage)?;
    if config.disabled {
        return Err(Error::Disabled);
    }
    let mut links = config.links.iter().filter(|(key, _)| key.starts_with(&pin));
    let (key, link) = links.next().ok_or(Error::Denied)?;
    if links.next().is_some() || link.internet.is_none() {
        return Err(Error::Denied);
    }
    Ok((Identity::existing(&config)?, key.clone(), link.clone()))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires explicit selection of an existing internet-enabled peer and the local credential store"]
async fn paired_wan_reconnect() -> Result<()> {
    if std::env::var_os("DOGCODES_WAN_TEST_PORT").is_some() {
        return Err(Error::Invalid);
    }
    let operations = std::env::var("DOGCODES_WAN_PROBES").unwrap_or_default();
    let ids = operations
        .split_whitespace()
        .map(|v| uuid::Uuid::parse_str(v).map_err(|_| Error::Invalid))
        .collect::<Result<Vec<_>>>()?;
    if ids.len() > 8 {
        return Err(Error::Invalid);
    }
    let mut previous = None;
    for direct in [false, true] {
        let (identity, key, link) = tokio::task::spawn_blocking(paired)
            .await
            .map_err(|_| Error::Identity)??;
        let generation = link.internet.as_ref().ok_or(Error::Denied)?;
        let route = system_vault(format!("out-{}-{generation}", link.id), None)
            .await?
            .ok_or(Error::Identity)?;
        let mut channel = connect_route(&identity, &key, &route, direct).await?;
        if !direct && channel.2 != "relay" {
            return Err(Error::Network);
        }
        let check = async {
            let Reply::Catalog {
                environment,
                projects,
                assistants,
                ..
            } = read(
                &mut channel,
                Request::Catalog {
                    link: link.id.clone(),
                    offset: 0,
                },
            )
            .await?
            else {
                return Err(Error::Denied);
            };
            let windows = environment.is_some_and(|os| os.starts_with("windows"));
            let mut answers = vec![];
            for id in &ids {
                let request = serde_json::from_value(
                    json!({"operation":id,"target":{"kind":"machine"},"action":{"kind":"result"}}),
                )
                .map_err(|_| Error::Invalid)?;
                let Reply::Mention {
                    running: false,
                    waiting: false,
                    failed: false,
                    question,
                    answer,
                } = read(
                    &mut channel,
                    Request::Mention {
                        link: link.id.clone(),
                        request,
                    },
                )
                .await?
                else {
                    return Err(Error::Conflict);
                };
                let tag = format!("WAN6-{} ", &id.to_string()[..8]);
                if !question.starts_with(&tag) || !answer.starts_with(&tag) {
                    return Err(Error::Conflict);
                }
                answers.push(answer);
            }
            eprintln!(
                "path={} windows={windows} projects={} agents={} completed_probes={}",
                channel.2,
                projects.len(),
                assistants.unwrap_or_default().len(),
                answers.len()
            );
            Ok((key, link.id, windows, answers))
        };
        let current = timeout(Duration::from_secs(60), check)
            .await
            .map_err(|_| Error::Network)??;
        if previous.as_ref().is_some_and(|old| old != &current) {
            return Err(Error::Conflict);
        }
        previous = Some(current);
        drop(channel);
    }
    Ok(())
}
