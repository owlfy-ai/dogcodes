//! Private material stays in the OS credential store. Only public pins and grants go to disk.
use super::{Config, Error, Result};
use std::{io::Write, path::Path};
use zeroize::Zeroizing;

pub(super) struct Identity {
    pub public: [u8; 32],
    pub private: Zeroizing<[u8; 32]>,
}

impl Identity {
    pub fn generate() -> Result<Self> {
        let key = dogcodes_endpoint::keypair().map_err(|_| Error::Identity)?;
        let private = Zeroizing::new(key.private);
        Ok(Self {
            private: Zeroizing::new(private.as_slice().try_into().map_err(|_| Error::Identity)?),
            public: key.public.try_into().map_err(|_| Error::Identity)?,
        })
    }

    fn entry(id: &str) -> Result<keyring::Entry> {
        keyring::Entry::new("ai.owlfy.dogcodes.lan", id).map_err(|_| Error::Identity)
    }
    pub(super) fn existing(config: &Config) -> Result<Self> {
        let secret = Zeroizing::new(
            Self::entry(&config.identity)?
                .get_secret()
                .map_err(|_| Error::Identity)?,
        );
        let key = Self {
            public: super::decode_key(&config.identity)?,
            private: Zeroizing::new(secret.as_slice().try_into().map_err(|_| Error::Identity)?),
        };
        Ok(key)
    }
    pub fn load(directory: &Path) -> Result<(Self, Config)> {
        match std::fs::read(directory.join("peers.json")) {
            Ok(bytes) => {
                let config: Config = serde_json::from_slice(&bytes).map_err(|_| Error::Storage)?;
                let key = Self::existing(&config)?;
                Ok((key, config))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let key = Self::generate()?;
                let config = Config {
                    identity: hex::encode(key.public),
                    ..Config::default()
                };
                let credential = Self::entry(&config.identity)?;
                credential
                    .set_secret(key.private.as_slice())
                    .map_err(|_| Error::Identity)?;
                if let Err(e) = save(directory, &config) {
                    let _ = credential.delete_credential();
                    return Err(e);
                }
                Ok((key, config))
            }
            Err(_) => Err(Error::Storage),
        }
    }
}

pub(super) fn save(directory: &Path, config: &Config) -> Result<()> {
    std::fs::create_dir_all(directory).map_err(|_| Error::Storage)?;
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|_| Error::Storage)?;
    let bytes = serde_json::to_vec(config).map_err(|_| Error::Storage)?;
    file.write_all(&bytes)
        .and_then(|()| file.as_file().sync_all())
        .map_err(|_| Error::Storage)?;
    file.persist(directory.join("peers.json"))
        .map_err(|_| Error::Storage)?;
    Ok(())
}
