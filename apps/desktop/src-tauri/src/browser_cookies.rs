//! Imports only the selected site's cookies, from a user-selected file.
use serde_json::{Value, json};
use std::{io::Read, path::Path};

const MAX_FILE: u64 = 64 * 1024 * 1024;
const MAX_COOKIES: usize = 300;

struct Cookie<'a> {
    domain: &'a str,
    name: &'a str,
    value: &'a str,
    path: &'a str,
    expiry: Option<f64>,
    secure: bool,
    http_only: bool,
    same_site: Option<&'a str>,
    host_only: bool,
}

impl Cookie<'_> {
    fn for_site(self, site: &str) -> Option<Value> {
        let domain = self.domain.trim_start_matches('.');
        if !matches_site(site, domain, self.host_only)
            || self.name.is_empty()
            || self.name.len() + self.value.len() > 4096
            || !self.path.starts_with('/')
        {
            return None;
        }
        let scheme = if self.secure { "https" } else { "http" };
        let mut value = json!({
            "url": format!("{scheme}://{domain}/"),"path":self.path,
            "name":self.name,"value":self.value,"secure":self.secure,"httpOnly":self.http_only,
        });
        if !self.host_only {
            value["domain"] = json!(format!(".{domain}"));
        }
        if let Some(expiry) = self.expiry {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0.0, |elapsed| elapsed.as_secs_f64());
            if !expiry.is_finite() || expiry <= now {
                return None;
            }
            value["expires"] = json!(expiry);
        }
        if let Some(same_site) = self.same_site {
            value["sameSite"] = json!(same_site);
        }
        Some(value)
    }
}

fn matches_site(site: &str, domain: &str, host_only: bool) -> bool {
    site == domain
        || (!host_only
            && !domain.is_empty()
            && site
                .strip_suffix(domain)
                .is_some_and(|prefix| prefix.ends_with('.')))
}

pub(crate) fn read(path: &Path, site: &str, source: &str) -> Result<Vec<Value>, String> {
    let file = std::fs::File::open(path).map_err(|_| "Could not open the selected cookie file.")?;
    let file_size = file
        .metadata()
        .map_err(|_| "Could not read cookie file size.")?
        .len();
    if file_size > MAX_FILE {
        return Err("The cookie file is too large.".into());
    }
    let mut header = [0; 16];
    let length = (&file)
        .read(&mut header)
        .map_err(|_| "Could not read cookie file.")?;
    let detected = if header.starts_with(b"SQLite format 3\0") {
        "Chrome"
    } else if header.starts_with(b"cook") {
        "Safari"
    } else {
        "JSON"
    };
    if detected != source {
        return Err("Choose the cookie file for the selected browser.".into());
    }
    let cookies = if header.starts_with(b"SQLite format 3\0") {
        chromium(path, site)?
    } else {
        let mut bytes = header[..length].to_vec();
        file.take(MAX_FILE + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Could not read cookie file.")?;
        if bytes.len() as u64 > MAX_FILE {
            return Err("The cookie file is too large.".into());
        }
        if bytes.starts_with(b"cook") {
            safari(&bytes, site).ok_or("The Safari cookie file is invalid.")?
        } else {
            export_json(&bytes, site)?
        }
    };
    if cookies.is_empty() {
        return Err("The selected file contains no importable cookies for this site.".into());
    }
    Ok(cookies)
}

fn export_json(bytes: &[u8], site: &str) -> Result<Vec<Value>, String> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| "Choose a Chrome or Safari cookie file, or a cookie JSON export.")?;
    let entries = value
        .as_array()
        .or_else(|| value["cookies"].as_array())
        .ok_or("The cookie export is invalid.")?;
    Ok(entries
        .iter()
        .filter_map(|entry| {
            let domain = entry["domain"].as_str()?;
            if entry.get("partitionKey").is_some_and(|key| !key.is_null()) {
                return None;
            }
            Cookie {
                domain,
                name: entry["name"].as_str()?,
                value: entry["value"].as_str()?,
                path: entry["path"].as_str().unwrap_or("/"),
                secure: entry["secure"].as_bool().unwrap_or(false),
                http_only: entry["httpOnly"].as_bool().unwrap_or(false),
                expiry: entry["expirationDate"]
                    .as_f64()
                    .or_else(|| entry["expires"].as_f64())
                    .filter(|seconds| *seconds > 0.0),
                same_site: match entry["sameSite"].as_str() {
                    Some("strict" | "Strict") => Some("Strict"),
                    Some("lax" | "Lax") => Some("Lax"),
                    Some("none" | "None" | "no_restriction") => Some("None"),
                    _ => None,
                },
                host_only: entry["hostOnly"]
                    .as_bool()
                    .unwrap_or(!domain.starts_with('.')),
            }
            .for_site(site)
        })
        .take(MAX_COOKIES)
        .collect())
}

fn word(bytes: &[u8], offset: usize, little_endian: bool) -> Option<usize> {
    let raw = bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
    Some(if little_endian {
        u32::from_le_bytes(raw)
    } else {
        u32::from_be_bytes(raw)
    } as usize)
}

fn safari(bytes: &[u8], site: &str) -> Option<Vec<Value>> {
    let pages = word(bytes, 4, false)?;
    let mut next = 8usize.checked_add(pages.checked_mul(4)?)?;
    bytes.get(..next)?;
    let mut cookies = Vec::new();
    for index in 0..pages {
        let page_size = word(bytes, 8 + index * 4, false)?;
        let end = next.checked_add(page_size)?;
        let page = bytes.get(next..end)?;
        next = end;
        let records = word(page, 4, true)?;
        let min = 12usize.checked_add(records.checked_mul(4)?)?;
        page.get(..min)?;
        for index in 0..records {
            let start = word(page, 8 + index * 4, true)?;
            let record_size = word(page, start, true)?;
            if start < min || record_size < 56 {
                return None;
            }
            let record = page.get(start..start.checked_add(record_size)?)?;
            let field = |offset| {
                let start = word(record, offset, true)?;
                if start < 56 {
                    return None;
                }
                let data = record.get(start..)?;
                std::str::from_utf8(data.get(..data.iter().position(|byte| *byte == 0)?)?).ok()
            };
            let domain = field(16)?;
            let flags = word(record, 8, true)?;
            let expiry = f64::from_le_bytes(record.get(40..48)?.try_into().ok()?);
            if let Some(cookie) = (Cookie {
                domain,
                name: field(20)?,
                value: field(28)?,
                path: field(24)?,
                secure: flags & 1 != 0,
                http_only: flags & 4 != 0,
                expiry: (expiry > 0.0).then_some(expiry + 978_307_200.0),
                // The binary format keeps no SameSite; Chromium applies its default.
                same_site: None,
                host_only: !domain.starts_with('.'),
            })
            .for_site(site)
            {
                cookies.push(cookie);
                if cookies.len() == MAX_COOKIES {
                    return Some(cookies);
                }
            }
        }
    }
    Some(cookies)
}

fn chromium(path: &Path, site: &str) -> Result<Vec<Value>, String> {
    use rusqlite::{Connection, OpenFlags};
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| "Could not open the Chrome cookie database. Close Chrome and try again.")?;
    let version: i32 = db
        .query_row(
            "SELECT CAST(value AS INTEGER) FROM meta WHERE key='version'",
            [],
            |row| row.get(0),
        )
        .map_err(|_| "Unsupported Chrome cookie database.")?;
    let mut statement = db.prepare(
        "SELECT host_key,name,value,encrypted_value,path,expires_utc,is_secure,is_httponly,samesite
         FROM cookies WHERE top_frame_site_key='' AND
         (host_key=?1 OR host_key=('.'||?1) OR (substr(host_key,1,1)='.' AND substr(?1, 1-length(host_key))=substr(host_key,2)
         AND substr(?1, -length(host_key), 1)='.')) LIMIT 300"
    ).map_err(|_| "Unsupported Chrome cookie database.")?;
    let mut rows = statement
        .query([site])
        .map_err(|_| "Could not read Chrome cookies.")?;
    let mut result = Vec::new();
    #[cfg(target_os = "macos")]
    let mut key = None;
    while let Some(row) = rows.next().map_err(|_| "Could not read Chrome cookies.")? {
        let invalid = |_| "Invalid Chrome cookie row.";
        let domain: &str = row
            .get_ref(0)
            .map_err(invalid)?
            .as_str()
            .map_err(|_| "Invalid Chrome cookie host.")?;
        let name: String = row.get(1).map_err(invalid)?;
        let value: String = row.get(2).map_err(invalid)?;
        let encrypted: Vec<u8> = row.get(3).map_err(invalid)?;
        #[cfg(target_os = "macos")]
        let decoded;
        let value = if encrypted.is_empty() {
            value.as_str()
        } else {
            #[cfg(not(target_os = "macos"))]
            {
                continue;
            }
            #[cfg(target_os = "macos")]
            {
                let Some(payload) = encrypted.strip_prefix(b"v10") else {
                    continue;
                };
                if key.is_none() {
                    key = Some(chrome_key()?);
                }
                let Some(plaintext) = key
                    .as_ref()
                    .and_then(|key| decrypt(payload, key, domain, version))
                else {
                    continue;
                };
                decoded = zeroize::Zeroizing::new(plaintext);
                decoded.as_str()
            }
        };
        let path: String = row.get(4).map_err(invalid)?;
        let expiry: i64 = row.get(5).map_err(invalid)?;
        let secure: bool = row.get(6).map_err(invalid)?;
        let http_only: bool = row.get(7).map_err(invalid)?;
        let same_site: i64 = row.get(8).map_err(invalid)?;
        if let Some(cookie) = (Cookie {
            domain,
            name: &name,
            value,
            path: &path,
            // Microseconds since 1601-01-01.
            expiry: u64::try_from(expiry)
                .ok()
                .filter(|micros| *micros > 0)
                .map(|micros| {
                    std::time::Duration::from_micros(micros).as_secs_f64() - 11_644_473_600.0
                }),
            secure,
            http_only,
            same_site: match same_site {
                0 => Some("None"),
                1 => Some("Lax"),
                2 => Some("Strict"),
                _ => None,
            },
            host_only: !domain.starts_with('.'),
        })
        .for_site(site)
        {
            result.push(cookie);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = version;
    Ok(result)
}

#[cfg(target_os = "macos")]
fn chrome_key() -> Result<zeroize::Zeroizing<[u8; 16]>, String> {
    let output = std::process::Command::new("/usr/bin/security")
        .args(["find-generic-password", "-w", "-s", "Chrome Safe Storage"])
        .output()
        .map_err(|_| "Chrome Keychain access failed.")?;
    if !output.status.success() {
        return Err("Chrome Keychain access was unavailable or declined.".into());
    }
    let password = zeroize::Zeroizing::new(output.stdout);
    let mut key = zeroize::Zeroizing::new([0; 16]);
    let password = password.strip_suffix(b"\n").unwrap_or(&password);
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(password, b"saltysalt", 1003, &mut *key);
    Ok(key)
}

#[cfg(target_os = "macos")]
fn decrypt(payload: &[u8], key: &[u8; 16], domain: &str, version: i32) -> Option<String> {
    use aes::cipher::{BlockDecryptMut, KeyIvInit, block_padding::Pkcs7};
    use sha2::{Digest, Sha256};
    let mut buffer = zeroize::Zeroizing::new(payload.to_vec());
    let plaintext = cbc::Decryptor::<aes::Aes128>::new(key.into(), (&[b' '; 16]).into())
        .decrypt_padded_mut::<Pkcs7>(&mut buffer)
        .ok()?;
    let content = if version >= 24 {
        plaintext.strip_prefix(Sha256::digest(domain.as_bytes()).as_slice())?
    } else {
        plaintext
    };
    std::str::from_utf8(content).ok().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_preserves_scope_and_excludes_other_sites() {
        let json_export = br#"[
            {"domain":"app.example.com","hostOnly":true,"path":"/account","name":"host","value":"sample","secure":true,"httpOnly":true,"sameSite":"strict"},
            {"domain":".example.com","name":"shared","value":"sample"},
            {"domain":"sibling.example.com","name":"sibling","value":"sample"},
            {"domain":"app.example.com","name":"expired","value":"sample","expires":1},
            {"domain":"app.example.com","name":"partitioned","value":"sample","partitionKey":{"topLevelSite":"https://example.org"}}
        ]"#;
        let imported = export_json(json_export, "app.example.com").unwrap();
        assert_eq!(imported.len(), 2);
        assert_eq!(imported[0]["url"], "https://app.example.com/");
        assert!(imported[0].get("domain").is_none());
        assert_eq!(imported[0]["path"], "/account");
        assert_eq!(imported[0]["httpOnly"], true);
        assert_eq!(imported[0]["sameSite"], "Strict");
        assert_eq!(imported[1]["domain"], ".example.com");
    }

    #[test]
    fn chrome_database_selects_only_matching_unpartitioned_cookies() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("Cookies");
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(
            "
            CREATE TABLE meta (key TEXT, value TEXT);
            INSERT INTO meta VALUES ('version','24');
            CREATE TABLE cookies (host_key TEXT,name TEXT,value TEXT,encrypted_value BLOB,path TEXT,
                expires_utc INT,is_secure INT,is_httponly INT,samesite INT,top_frame_site_key TEXT);
            INSERT INTO cookies VALUES ('.example.com','parent','dummy',X'','/',0,1,1,1,''),
              ('app.example.com','host','dummy',X'','/',0,1,1,1,''),
              ('example.com','host-parent','dummy',X'','/',0,1,1,1,''),
              ('other.example.com','unrelated','dummy',X'','/',0,1,1,1,''),
              ('app.example.com','partitioned','dummy',X'','/',0,1,1,1,'https://other.invalid');
        ",
        )
        .unwrap();
        drop(db);
        assert!(read(&path, "app.example.com", "Safari").is_err());
        let imported = read(&path, "app.example.com", "Chrome").unwrap();
        assert_eq!(
            imported
                .iter()
                .map(|cookie| cookie["name"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["parent", "host"]
        );
    }

    #[test]
    fn safari_binary_reader_preserves_flags_and_rejects_truncation() {
        let mut record = vec![0; 56];
        record[8..12].copy_from_slice(&5u32.to_le_bytes());
        for (offset, text) in [(16, "example.com"), (20, "auth"), (24, "/"), (28, "dummy")] {
            let text_offset = u32::try_from(record.len()).unwrap();
            record[offset..offset + 4].copy_from_slice(&text_offset.to_le_bytes());
            record.extend_from_slice(text.as_bytes());
            record.push(0);
        }
        let record_size = u32::try_from(record.len()).unwrap();
        record[0..4].copy_from_slice(&record_size.to_le_bytes());
        let mut page = vec![0; 16];
        page[4..8].copy_from_slice(&1u32.to_le_bytes());
        page[8..12].copy_from_slice(&16u32.to_le_bytes());
        page.extend(record);
        let mut bytes = b"cook".to_vec();
        bytes.extend_from_slice(&1u32.to_be_bytes());
        bytes.extend_from_slice(&u32::try_from(page.len()).unwrap().to_be_bytes());
        bytes.extend(page);
        let imported = safari(&bytes, "example.com").unwrap();
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0]["secure"], true);
        assert_eq!(imported[0]["httpOnly"], true);
        assert!(imported[0].get("sameSite").is_none());
        assert!(safari(&bytes[..bytes.len() - 1], "example.com").is_none());
    }
}
