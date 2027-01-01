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
    let b = vault::read(ACCOUNT).ok_or("Can't read the saved API key. Open Settings and add the key again")?;
    String::from_utf8(b).map_err(|_| "The saved API key is damaged. Open Settings and add the key again".into())
}

/// Where the system keeps passwords.
#[cfg(target_os = "macos")]
mod vault {
    use super::SERVICE;
    use security_framework::passwords;

    pub fn read(account: &str) -> Option<Vec<u8>> {
        passwords::get_generic_password(SERVICE, account).ok()
    }
    pub fn save(account: &str, key: &str) -> bool {
        passwords::set_generic_password(SERVICE, account, key.as_bytes()).is_ok()
    }
    pub fn remove(account: &str) {
        let _ = passwords::delete_generic_password(SERVICE, account);
    }
}

/// Where the system keeps passwords.
#[cfg(not(target_os = "macos"))]
mod vault {
    use super::SERVICE;

    fn entry(account: &str) -> Option<keyring::Entry> {
        keyring::Entry::new(SERVICE, account).ok()
    }
    pub fn read(account: &str) -> Option<Vec<u8>> {
        entry(account)?.get_password().ok().map(String::into_bytes)
    }
    pub fn save(account: &str, key: &str) -> bool {
        entry(account).is_some_and(|e| e.set_password(key).is_ok())
    }
    pub fn remove(account: &str) {
        if let Some(e) = entry(account) {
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
        let saved = tokio::task::spawn_blocking(move || vault::save(ACCOUNT, &k)).await.map_err(|e| e.to_string())?;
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
        let _ = tokio::task::spawn_blocking(|| vault::remove(ACCOUNT)).await;
    }
    let _ = std::fs::remove_file(marker_file());
    Ok(view().await)
}

const CUSTOM: &str = "openai-compatible";

/// The address and key are always read from a single credential. Metadata is display-only.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Custom {
    pub base_url: String,
    pub model: String,
    pub key: String,
    pub generation: uuid::Uuid,
}

fn custom_file() -> PathBuf {
    crate::folders::config_dir().join("byok.json")
}
pub fn custom_saved() -> bool {
    custom_file().is_file()
}
pub fn custom_view() -> Value {
    let raw = std::fs::read(custom_file())
        .ok()
        .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
        .unwrap_or_default();
    json!({"installed":custom_saved(),"base_url":raw["base_url"],"model":raw["model"],"last4":raw["last4"]})
}

pub fn custom_load() -> Result<Custom, String> {
    if !custom_saved() || test_url().is_some() {
        return Err("Set up BYOK in Settings first".into());
    }
    let bytes = vault::read(CUSTOM).ok_or("Can't read the BYOK credential")?;
    serde_json::from_slice(&bytes).map_err(|_| "Save the BYOK credential again".into())
}

fn endpoint(value: &str) -> Result<String, String> {
    let error = "Use an HTTPS base URL or a local HTTP URL, without credentials, query or fragment";
    let url = reqwest::Url::parse(value.trim()).map_err(|_| error)?;
    let local = url.host_str().is_some_and(|h| matches!(h, "localhost" | "127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || url.scheme() == "http" && local)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(error.into());
    }
    let base = url.as_str().trim_end_matches('/');
    if base.ends_with("/chat/completions") {
        return Err("Enter the base URL without /chat/completions".into());
    }
    Ok(base.into())
}

pub async fn update_custom(data: Value) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        if test_url().is_some() {
            return Err("BYOK is disabled in test mode".into());
        }
        if data["remove"] == true {
            vault::remove(CUSTOM);
            if custom_saved() {
                std::fs::remove_file(custom_file()).map_err(|e| e.to_string())?;
            }
            return Ok(custom_view());
        }
        let field = |name: &str| data[name].as_str().unwrap_or_default().trim().to_owned();
        let (base_url, model, key) = (endpoint(&field("base_url"))?, field("model"), field("key"));
        if model.is_empty()
            || model.len() > 256
            || model.chars().any(char::is_control)
            || key.is_empty()
            || key.len() > 1024
            || !key.chars().all(|c| c.is_ascii_graphic())
        {
            return Err("Enter a model ID and API key".into());
        }
        let marker = json!({"base_url":base_url,"model":model,"last4":if key.len()>8 {&key[key.len()-4..]} else {"…"}});
        let value = serde_json::to_string(&Custom { base_url, model, key, generation: uuid::Uuid::new_v4() })
            .map_err(|e| e.to_string())?;
        std::fs::create_dir_all(crate::folders::config_dir()).map_err(|e| e.to_string())?;
        if !vault::save(CUSTOM, &value) {
            return Err("This computer didn't allow saving the key".into());
        }
        std::fs::write(custom_file(), marker.to_string()).map_err(|e| e.to_string())?;
        Ok(custom_view())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn byok_validates_the_destination() {
        assert_eq!(endpoint("https://example.org/v1/").unwrap(), "https://example.org/v1");
        assert!(endpoint("http://localhost:1234/v1").is_ok());
        for url in [
            "http://example.org",
            "https://user:pass@example.org",
            "https://example.org/?key=x",
            "https://example.org/v1/chat/completions",
            "file:///tmp",
        ] {
            assert!(endpoint(url).is_err());
        }
    }
}
