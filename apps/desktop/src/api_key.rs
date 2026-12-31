//! The user's OpenRouter key. It lives only in the macOS Keychain or the Windows Credential Manager. The api.json file next to the settings only records that a key exists and its last four characters.
use serde_json::{Value, json};
use std::{path::PathBuf, time::Duration};

const SERVICE: &str = "TakeWorks";
const ACCOUNT: &str = "openrouter";
const BASE_URL: &str = "https://openrouter.ai/api/v1";

/// The test build points at a fake server on this same machine. In that case it never touches the real key.
fn test_url() -> Option<String> {
    std::env::var("SK_API_ADDRESS").ok().filter(|x| x.starts_with("http://127.0.0.1:"))
}

pub fn base_url() -> String {
    test_url().unwrap_or_else(|| BASE_URL.into())
}

pub fn load() -> Result<String, String> {
    if test_url().is_some() {
        return Ok("thu".into());
    }
    let b = vault::read().ok_or("Can't read the saved API key. Open Settings and add the key again")?;
    String::from_utf8(b).map_err(|_| "The saved API key is damaged. Open Settings and add the key again".into())
}

/// Where the system keeps passwords.
#[cfg(target_os = "macos")]
mod vault {
    use super::{ACCOUNT, SERVICE};
    use security_framework::passwords;

    pub fn read() -> Option<Vec<u8>> {
        passwords::get_generic_password(SERVICE, ACCOUNT).ok()
    }
    pub fn save(key: &str) -> bool {
        passwords::set_generic_password(SERVICE, ACCOUNT, key.as_bytes()).is_ok()
    }
    pub fn remove() {
        let _ = passwords::delete_generic_password(SERVICE, ACCOUNT);
    }
}

/// Where the system keeps passwords.
#[cfg(not(target_os = "macos"))]
mod vault {
    use super::{ACCOUNT, SERVICE};

    fn entry() -> Option<keyring::Entry> {
        keyring::Entry::new(SERVICE, ACCOUNT).ok()
    }
    pub fn read() -> Option<Vec<u8>> {
        entry()?.get_password().ok().map(String::into_bytes)
    }
    pub fn save(key: &str) -> bool {
        entry().is_some_and(|e| e.set_password(key).is_ok())
    }
    pub fn remove() {
        if let Some(e) = entry() {
            let _ = e.delete_credential();
        }
    }
}

fn marker_file() -> PathBuf {
    crate::folders::config_dir().join("api.json")
}

/// Whether the user saved a key. Does not open the Keychain.
pub fn is_saved() -> bool {
    marker_file().is_file()
}

pub fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())
}

/// The remaining quota of a key. Costs no money.
async fn check(k: &str) -> Result<Value, String> {
    let r = client()?
        .get(format!("{}/key", base_url()))
        .bearer_auth(k)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|_| "Can't reach OpenRouter. Check your connection and retry".to_string())?;
    match r.status().as_u16() {
        200 => {}
        401 | 403 => return Err("OpenRouter doesn't accept this key. Copy it again and retry".into()),
        m => return Err(format!("OpenRouter has a problem ({m}). Try again later")),
    }
    let b = r.bytes().await.map_err(|e| e.to_string())?;
    let v: Value =
        serde_json::from_slice(&b).map_err(|_| "OpenRouter sent an unexpected answer. Try again later".to_string())?;
    Ok(json!({"left": v["data"]["limit_remaining"], "used": v["data"]["usage"]}))
}

pub async fn view() -> Value {
    let exists = marker_file().is_file();
    let v = if exists { tokio::task::spawn_blocking(load).await.ok().and_then(Result::ok) } else { None };
    let h = match v {
        Some(k) => check(&k).await.ok(),
        None => None,
    };
    let tail = std::fs::read(marker_file())
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .map(|v| v["last4"].clone())
        .unwrap_or(Value::Null);
    json!({"installed": exists, "last4": tail, "budget": h})
}

pub async fn set(k: &str) -> Result<Value, String> {
    let k = k.trim().to_owned();
    if k.len() < 20 || k.len() > 300 || !k.chars().all(|c| c.is_ascii_graphic()) {
        return Err("That doesn't look like a key. OpenRouter keys start with sk-or-".into());
    }
    check(&k).await?;
    let tail: String = k[k.len() - 4..].into();
    if test_url().is_none() {
        let saved = tokio::task::spawn_blocking(move || vault::save(&k)).await.map_err(|e| e.to_string())?;
        if !saved {
            return Err("This computer didn't allow saving the key".into());
        }
    }
    let f = marker_file();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    std::fs::write(f, json!({"last4": tail}).to_string()).map_err(|e| e.to_string())?;
    Ok(view().await)
}

pub async fn remove() -> Result<Value, String> {
    if test_url().is_none() {
        let _ = tokio::task::spawn_blocking(vault::remove).await;
    }
    let _ = std::fs::remove_file(marker_file());
    Ok(view().await)
}
