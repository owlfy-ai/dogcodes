use super::{Credential, Environment, Failure, Kind, credential, home, json, key, unavailable};
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs::File,
    io::{BufReader, Read},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Default)]
enum Region {
    #[default]
    China,
    Global,
}

impl Region {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "cn" => Some(Self::China),
            "en" | "global" => Some(Self::Global),
            _ => None,
        }
    }

    fn namespace(self) -> &'static str {
        match self {
            Self::China => "cn",
            Self::Global => "en",
        }
    }

    fn plan_endpoint(self) -> &'static str {
        match self {
            Self::China => "https://www.minimax.cn/v1/token_plan/remains",
            Self::Global => "https://www.minimax.io/v1/token_plan/remains",
        }
    }

    // MiniMax Code uses this account route with OAuth access tokens. The public
    // Token Plan endpoint accepts a subscription API key instead.
    fn account_endpoint(self) -> &'static str {
        match self {
            Self::China => "https://www.minimaxi.com/v1/api/openplatform/coding_plan/remains",
            Self::Global => "https://platform.minimax.io/v1/api/openplatform/coding_plan/remains",
        }
    }

    fn auth_directory(self, root: &Path) -> PathBuf {
        root.join("auth/prod")
            .join(self.namespace())
            .join("mcode-public")
    }
}

fn root(env: &Environment) -> Result<PathBuf, Failure> {
    if let Some(dir) = ["MINIMAX_DATA_DIR", "MAVIS_DATA_DIR"]
        .into_iter()
        .filter_map(|name| env.get(name).map(|value| value.trim()))
        .find(|dir| !dir.is_empty())
    {
        let dir = PathBuf::from(dir);
        return if dir.is_absolute() {
            Ok(dir)
        } else {
            Err(unavailable("MiniMax Code data directory must be absolute"))
        };
    }
    let profile = env.get("MINIMAX_PROFILE").map_or("", String::as_str);
    if matches!(profile, "" | "default") {
        return Ok(home(env)?.join(".minimax"));
    }
    if profile.len() > 64
        || !profile.as_bytes()[0].is_ascii_alphanumeric()
        || !profile
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        || profile.contains("..")
        || profile.ends_with('.')
    {
        return Err(unavailable("MiniMax Code profile is invalid"));
    }
    Ok(home(env)?.join(format!(".minimax-{profile}")))
}

fn region(env: &Environment, root: Option<&Path>) -> Region {
    env.get("MAVIS_REGION")
        .and_then(|value| Region::parse(value))
        .or_else(|| {
            let root = root?;
            let preference = json(&root.join("preferences/mcode-region.json")).ok()?;
            if let Some(region) = preference["regions"]["prod"]
                .as_str()
                .and_then(Region::parse)
            {
                return Some(region);
            }
            let signed_in = |region: Region| {
                json(&region.auth_directory(root).join("auth-state.json")).is_ok_and(|state| {
                    state["buildEnv"] == "prod"
                        && state["region"] == region.namespace()
                        && matches!(
                            state["status"].as_str(),
                            Some("authenticated" | "refreshing")
                        )
                })
            };
            (signed_in(Region::Global) && !signed_in(Region::China)).then_some(Region::Global)
        })
        .unwrap_or_default()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthFile {
    schema_version: u64,
    records: HashMap<String, OAuthRecord>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OAuthRecord {
    access_token: String,
    client_id: String,
    generation: u64,
    expires_at_ms: i64,
}

fn private_file(path: &Path, limit: u64) -> Option<File> {
    let metadata = path.symlink_metadata().ok()?;
    if !metadata.is_file() || metadata.len() > limit {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return None;
        }
    }
    File::open(path).ok()
}

fn oauth_token(root: &Path, region: Region) -> Option<String> {
    let namespace = region.auth_directory(root);
    let state_path = namespace.join("auth-state.json");
    let state = json(&state_path).ok()?;
    if state["status"] != "authenticated"
        || state["storeKind"] != "file"
        || state["clientId"] != "mcode-public"
    {
        return None;
    }
    let generation = state["generation"].as_u64()?;
    // Deserialize only access-token fields. MiniMax Code owns refresh, rotation, and logout.
    let file = private_file(&namespace.join("auth.json"), 1024 * 1024)?;
    let auth: AuthFile = serde_json::from_reader(BufReader::new(file).take(1024 * 1024)).ok()?;
    if auth.schema_version != 1 {
        return None;
    }
    let now = chrono::Utc::now().timestamp_millis();
    let service = format!("com.minimax.mcode.oauth.prod.{}\0", region.namespace());
    let mut candidates = auth.records.iter().filter(|(name, record)| {
        name.starts_with(&service)
            && record.client_id == "mcode-public"
            && record.generation == generation
            && record.expires_at_ms > now
    });
    let (_, access) = candidates.next()?;
    if candidates.next().is_some() || json(&state_path).ok()? != state {
        return None;
    }
    key(Some(&access.access_token))
}

pub(super) fn discover(env: &Environment) -> Result<Credential, Failure> {
    // The remote login environment travels over SSH. Pass only the path there,
    // and read the subscription key on the machine performing the query.
    if let Some(path) = env
        .get("MINIMAX_PLAN_API_KEY_FILE")
        .filter(|path| !path.is_empty())
    {
        let not_configured = || Failure::new("login", "driver_not_configured");
        let path = Path::new(path);
        if !path.is_absolute() {
            return Err(not_configured());
        }
        let mut value = String::new();
        private_file(path, 16_384)
            .ok_or_else(not_configured)?
            .take(16_385)
            .read_to_string(&mut value)
            .map_err(|_| not_configured())?;
        let api_key = key(Some(&value)).ok_or_else(not_configured)?;
        let region = env
            .get("MINIMAX_PLAN_REGION")
            .filter(|value| !value.is_empty())
            .map_or_else(
                || Ok(region(env, root(env).ok().as_deref())),
                |value| Region::parse(value).ok_or_else(not_configured),
            )?;
        return Ok(credential(
            "MiniMax M Plan",
            region.plan_endpoint(),
            api_key,
            Kind::MiniMaxPlanKey,
        ));
    }
    let root = root(env)?;
    let region = region(env, Some(&root));
    let token =
        oauth_token(&root, region).ok_or_else(|| Failure::new("login", "authentication_failed"))?;
    Ok(credential(
        "MiniMax M Plan",
        region.account_endpoint(),
        token,
        Kind::MiniMaxCode,
    ))
}
