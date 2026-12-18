//! DNS-SD answers suggest routes only. Every read authenticates the pinned peer again.
use super::{Error, Result, label};
use mdns_sd::{IfKind, IfPredicate, ServiceDaemon, ServiceEvent, ServiceInfo};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    net::{IpAddr, Ipv4Addr, SocketAddrV4},
    sync::{Arc, Mutex},
};

const SERVICE: &str = "_dogcodes._tcp.local.";

fn private(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v4) if v4.is_private() || v4.is_link_local())
}

pub(super) fn addresses() -> Vec<Ipv4Addr> {
    let mut ips = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.ip() {
            IpAddr::V4(ip) if private(i.ip()) => Some(ip),
            _ => None,
        })
        .collect::<Vec<_>>();
    ips.sort_unstable();
    ips.dedup();
    ips
}

pub(super) fn local(addr: SocketAddrV4) -> bool {
    if cfg!(test) && addr.ip().is_loopback() {
        return true;
    }
    if !private(IpAddr::V4(*addr.ip())) || addr.port() < 1024 {
        return false;
    }
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .iter()
        .any(|iface| match &iface.addr {
            if_addrs::IfAddr::V4(v4) if private(iface.ip()) => {
                let mask = u32::from(v4.netmask);
                mask != 0
                    && (u32::from(v4.ip) & mask) == (u32::from(*addr.ip()) & mask)
                    && Some(*addr.ip()) != v4.broadcast
            }
            _ => false,
        })
}

#[derive(Clone, Serialize)]
pub(super) struct Nearby {
    pub name: String,
    pub addresses: Vec<SocketAddrV4>,
    pub instance: String,
    #[serde(skip)]
    tag: String,
}

impl Nearby {
    pub fn matches(&self, key: &[u8; 32]) -> bool {
        self.tag == tag(key, &self.instance)
    }
}

// A new nonce per start lets a paired computer locate its host after an IP change.
fn tag(key: &[u8; 32], nonce: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(nonce);
    hash.update(key);
    hex::encode(hash.finalize())
}

pub(super) struct Discovery {
    daemon: ServiceDaemon,
    service: String,
    found: Arc<Mutex<BTreeMap<String, Nearby>>>,
    watch: tokio::task::JoinHandle<()>,
}

impl Discovery {
    pub fn start(name: &str, port: u16, public: [u8; 32]) -> Result<Self> {
        let daemon = ServiceDaemon::new().map_err(|_| Error::Network)?;
        Self::publish(daemon, name, port, public, false)
    }

    #[cfg(test)]
    pub fn isolated(name: &str, port: u16, public: [u8; 32], multicast_port: u16) -> Result<Self> {
        let daemon = ServiceDaemon::new_with_port(multicast_port).map_err(|_| Error::Network)?;
        Self::publish(daemon, name, port, public, true)
    }

    fn publish(
        daemon: ServiceDaemon,
        name: &str,
        port: u16,
        public: [u8; 32],
        loopback: bool,
    ) -> Result<Self> {
        let nonce = uuid::Uuid::new_v4().simple().to_string();
        let fingerprint = tag(&public, &nonce);
        let properties = [
            ("v", "1"),
            ("label", name),
            ("instance", nonce.as_str()),
            ("tag", fingerprint.as_str()),
        ];
        let info = ServiceInfo::new(
            SERVICE,
            &nonce,
            &format!("{nonce}.local."),
            "",
            port,
            &properties[..],
        )
        .map_err(|_| Error::Network)?
        .enable_addr_auto();
        let events = (|| {
            if loopback {
                daemon.disable_interface(IfKind::All)?;
                daemon.enable_interface(IfKind::LoopbackV4)?;
            } else {
                daemon
                    .disable_interface(IfKind::Predicate(IfPredicate::new(|i| !private(i.ip()))))?;
            }
            let events = daemon.browse(SERVICE)?;
            daemon.register(info.clone())?;
            Ok::<_, mdns_sd::Error>(events)
        })()
        .map_err(|_| {
            let _ = daemon.shutdown();
            Error::Network
        })?;
        let found = Arc::new(Mutex::new(BTreeMap::new()));
        let peers = found.clone();
        let watch = tokio::spawn(async move {
            while let Ok(event) = events.recv_async().await {
                let Ok(mut rows) = peers.lock() else { break };
                match event {
                    ServiceEvent::ServiceResolved(s) => {
                        let Some(instance) = s.get_property_val_str("instance") else {
                            continue;
                        };
                        let Some(proof) = s.get_property_val_str("tag") else {
                            continue;
                        };
                        let Some(name) = s.get_property_val_str("label").and_then(label) else {
                            continue;
                        };
                        if s.get_property_val_str("v") != Some("1")
                            || instance == nonce
                            || uuid::Uuid::parse_str(instance).is_err()
                            || proof.len() != 64
                            || proof == tag(&public, instance)
                            || s.get_port() < 1024
                        {
                            continue;
                        }
                        let mut list = s
                            .get_addresses_v4()
                            .into_iter()
                            .filter(|ip| {
                                if loopback {
                                    ip.is_loopback()
                                } else {
                                    private(IpAddr::V4(*ip))
                                }
                            })
                            .map(|ip| SocketAddrV4::new(ip, s.get_port()))
                            .take(8)
                            .collect::<Vec<_>>();
                        list.sort_unstable();
                        list.retain(|addr| local(*addr));
                        if !list.is_empty()
                            && (rows.len() < 128 || rows.contains_key(s.get_fullname()))
                        {
                            rows.insert(
                                s.get_fullname().to_owned(),
                                Nearby {
                                    name,
                                    instance: instance.into(),
                                    addresses: list,
                                    tag: proof.into(),
                                },
                            );
                        }
                    }
                    ServiceEvent::ServiceRemoved(_, full) => {
                        rows.remove(&full);
                    }
                    _ => {}
                }
            }
        });
        Ok(Self {
            daemon,
            service: info.get_fullname().to_owned(),
            found,
            watch,
        })
    }

    pub fn nearby(&self) -> Vec<Nearby> {
        self.found
            .lock()
            .map(|rows| rows.values().cloned().collect())
            .unwrap_or_default()
    }

    pub fn routes(&self, key: &[u8; 32]) -> Vec<SocketAddrV4> {
        self.nearby()
            .into_iter()
            .filter(|n| n.matches(key))
            .flat_map(|n| n.addresses)
            .take(8)
            .collect()
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        self.watch.abort();
        let _ = self.daemon.unregister(&self.service);
        let _ = self.daemon.shutdown();
    }
}
