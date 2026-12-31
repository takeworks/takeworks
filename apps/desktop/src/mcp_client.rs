//! MCP that the user plugs into the app. The app connects and holds the key itself, the agent only asks the app to call for it, so it never sees the key.
use rmcp::{
    RoleClient, ServiceExt,
    model::{CallToolRequestParams, ContentBlock},
    service::RunningService,
    transport::{
        StreamableHttpClientTransport, TokioChildProcess, streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    io::Write,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(60); // npx downloading the package the first time can take a while
const CALL_TIMEOUT: Duration = Duration::from_secs(120);
const IDLE: Duration = Duration::from_secs(300);
const MAX_TEXT: usize = 60_000;

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct ToolEntry {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// The server says this tool is read-only. If it does not say, assume it may change something.
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub enabled: bool,
    /// The user's choice: ask before each call or not. Without one, only a tool that may change something asks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<bool>,
    /// How older files said "never ask". Read once and turned into `ask`.
    #[serde(default, skip_serializing)]
    no_ask: bool,
    #[serde(default)]
    pub input: Value,
}

impl ToolEntry {
    fn asks_first(&self) -> bool {
        self.ask.unwrap_or(!self.read_only)
    }
}

#[derive(Clone, Default, Serialize, Deserialize, Debug)]
pub struct ServerEntry {
    pub id: String,
    pub name: String,
    /// "http" or "command"
    pub kind: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    #[serde(rename = "env")]
    pub env_vars: BTreeMap<String, String>,
    #[serde(default)]
    pub enabled: bool,
    /// Empty means used for every project.
    #[serde(default)]
    pub projects: Vec<String>,
    #[serde(default)]
    pub tools: Vec<ToolEntry>,
}

#[derive(Default, Serialize, Deserialize)]
struct Store {
    #[serde(default)]
    servers: Vec<ServerEntry>,
    /// Lets other tools on this machine call into TakeWorks.
    #[serde(default)]
    #[serde(rename = "exposed")]
    server_enabled: bool,
}

type Connection = Arc<RunningService<RoleClient, ()>>;

/// What happened with a server since the app was opened.
#[derive(Clone, Default)]
struct Health {
    /// Why it could not be reached the last time.
    problem: Option<String>,
    /// Milliseconds since 1970.
    used: Option<u64>,
}

pub struct Mcp {
    f: PathBuf,
    store: Mutex<Store>,
    health: std::sync::Mutex<HashMap<String, Health>>,
    connections: Arc<Mutex<HashMap<String, (Connection, Instant)>>>,
}

/// Address for viewers: without the part after ? because some services put the key there.
fn redact(u: &str) -> String {
    match reqwest::Url::parse(u) {
        Ok(mut x) => {
            let has = x.query().is_some();
            x.set_query(None);
            let _ = x.set_password(None);
            format!("{x}{}", if has { "?…" } else { "" })
        }
        Err(_) => String::new(),
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn public_view(m: &ServerEntry, health: &Health) -> Value {
    json!({"problem": health.problem, "used": health.used, "id": m.id, "name": m.name, "kind": m.kind, "url": redact(&m.url), "command": m.command, "has_key": !m.key.is_empty(), "env": m.env_vars.keys().collect::<Vec<_>>(), "enabled": m.enabled, "projects": m.projects,
        "tools": m.tools.iter().map(|c| json!({"name": c.name, "description": c.description, "read_only": c.read_only, "enabled": c.enabled, "ask": c.asks_first()})).collect::<Vec<_>>()})
}

fn check_url(u: &str) -> Result<(), String> {
    let x = reqwest::Url::parse(u).map_err(|_| "That MCP address isn't valid".to_owned())?;
    let local = matches!(x.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if x.scheme() == "https" || x.scheme() == "http" && local {
        Ok(())
    } else {
        Err("The address must start with https unless it runs on this computer".into())
    }
}

impl Mcp {
    pub fn open(f: PathBuf) -> Self {
        let mut store: Store = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        for tool in store.servers.iter_mut().flat_map(|m| &mut m.tools).filter(|tool| tool.no_ask) {
            tool.ask.get_or_insert(false);
        }
        Mcp { f, store: Mutex::new(store), health: Default::default(), connections: Default::default() }
    }

    fn health(&self, id: &str) -> Health {
        self.health.lock().unwrap().get(id).cloned().unwrap_or_default()
    }

    /// Remembers whether the server could be reached.
    fn note<T>(&self, id: &str, reached: &Result<T, String>) {
        self.health.lock().unwrap().entry(id.to_owned()).or_default().problem = reached.as_ref().err().cloned();
    }

    /// Only the machine's owner can read this file because it contains the key.
    fn save(&self, k: &Store) -> Result<(), String> {
        let fail = |e: std::io::Error| format!("Couldn't save the MCP settings: {e}");
        if let Some(d) = self.f.parent() {
            std::fs::create_dir_all(d).map_err(fail)?;
        }
        let t = self.f.with_extension("part");
        let _ = std::fs::remove_file(&t);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut h = options.open(&t).map_err(fail)?;
        h.write_all(&serde_json::to_vec_pretty(k).unwrap()).map_err(fail)?;
        std::fs::rename(&t, &self.f).map_err(fail)
    }

    pub async fn list(&self) -> Value {
        let k = self.store.lock().await;
        json!({"servers": k.servers.iter().map(|m| public_view(m, &self.health(&m.id))).collect::<Vec<_>>(), "exposed": k.server_enabled})
    }

    pub async fn server_enabled(&self) -> bool {
        self.store.lock().await.server_enabled
    }

    /// The tools currently enabled for a project, with how to call them. If there are none, an empty array.
    pub async fn tools_for(&self, projects: Option<&str>) -> Value {
        let k = self.store.lock().await;
        let mut l = Vec::new();
        for m in k.servers.iter().filter(|m| applies_to(m, projects)) {
            for c in m.tools.iter().filter(|c| c.enabled) {
                l.push(json!({"server": m.id, "server_name": m.name, "name": c.name, "description": c.description, "input": c.input, "ask": c.asks_first()}));
            }
        }
        json!(l)
    }

    async fn connect(m: &ServerEntry) -> Result<Connection, String> {
        let connections = async {
            match m.kind.as_str() {
                "http" => {
                    check_url(&m.url)?;
                    let mut c = StreamableHttpClientTransportConfig::with_uri(m.url.as_str());
                    if !m.key.is_empty() {
                        c = c.auth_header(m.key.clone());
                    }
                    ().serve(StreamableHttpClientTransport::from_config(c))
                        .await
                        .map_err(|e| clean_error(&e.to_string(), m))
                }
                "command" => {
                    let (program, args) = m.command.split_first().ok_or("Enter a command to run")?;
                    let mut c = takeworks_agent::command(program, &crate::search_path::folders());
                    c.args(args).current_dir(crate::system::home());
                    for (k, _) in std::env::vars_os() {
                        let k = k.to_string_lossy();
                        if ["ELEVENLABS_", "ANTHROPIC_", "CLAUDE"].iter().any(|d| k.starts_with(d)) {
                            c.env_remove(&*k);
                        }
                    }
                    c.env("PATH", crate::search_path::folders()).envs(&m.env_vars);
                    let (t, _) =
                        TokioChildProcess::builder(c).stderr(std::process::Stdio::null()).spawn().map_err(|e| {
                            if e.kind() == std::io::ErrorKind::NotFound {
                                format!("This computer doesn't have the command {program}")
                            } else {
                                clean_error(&e.to_string(), m)
                            }
                        })?;
                    ().serve(t).await.map_err(|e| clean_error(&e.to_string(), m))
                }
                _ => Err("Unknown connection type".to_owned()),
            }
        };
        tokio::time::timeout(CONNECT_TIMEOUT, connections)
            .await
            .map_err(|_| "The MCP server didn't answer within a minute".to_owned())?
            .map(Arc::new)
    }

    /// A connection reused for calls close together, closed automatically after five minutes idle.
    async fn connection(&self, m: &ServerEntry) -> Result<Connection, String> {
        if let Some((n, used_at)) = self.connections.lock().await.get_mut(&m.id)
            && !n.is_closed()
        {
            *used_at = Instant::now();
            return Ok(n.clone());
        }
        let n = Self::connect(m).await;
        self.note(&m.id, &n);
        let n = n?;
        self.connections.lock().await.insert(m.id.clone(), (n.clone(), Instant::now()));
        let (store, id) = (self.connections.clone(), m.id.clone());
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(IDLE / 5).await;
                let mut k = store.lock().await;
                match k.get(&id) {
                    Some((x, used_at)) if used_at.elapsed() < IDLE && !x.is_closed() => {}
                    _ => {
                        k.remove(&id);
                        return;
                    }
                }
            }
        });
        Ok(n)
    }

    /// Test the connection and ask for the tool list. Old choices are kept, a new tool is only enabled automatically if it is read-only.
    async fn inspect(m: &mut ServerEntry) -> Result<Connection, String> {
        let n = Self::connect(m).await?;
        let l = tokio::time::timeout(CONNECT_TIMEOUT, n.list_all_tools())
            .await
            .map_err(|_| "The MCP server didn't list its tools".to_owned())?
            .map_err(|e| clean_error(&e.to_string(), m))?;
        let old = std::mem::take(&mut m.tools);
        m.tools = l
            .into_iter()
            .map(|t| {
                let read_only = t.annotations.as_ref().and_then(|a| a.read_only_hint).unwrap_or(false);
                // a tool that changes from read-only to possibly changing things must be left for the user to choose again
                let c = old.iter().find(|c| c.name == t.name && c.read_only == read_only);
                ToolEntry {
                    name: t.name.to_string(),
                    description: t.description.as_deref().unwrap_or("").chars().take(1500).collect(),
                    read_only,
                    enabled: c.map_or(read_only, |c| c.enabled),
                    ask: c.and_then(|c| c.ask),
                    no_ask: false,
                    input: Value::Object((*t.input_schema).clone()),
                }
            })
            .collect();
        Ok(n)
    }

    async fn disconnect(&self, id: &str) {
        self.connections.lock().await.remove(id); // when no holder is left it destroys itself, and the child process shuts down with it
    }

    /// Every change from Settings. Returns the new list.
    pub async fn update(&self, d: &Value) -> Result<Value, String> {
        if let Some(b) = d["exposed"].as_bool() {
            let mut k = self.store.lock().await;
            k.server_enabled = b;
            self.save(&k)?;
        } else if d["remove"] == true {
            let id = d["id"].as_str().unwrap_or("");
            let mut k = self.store.lock().await;
            k.servers.retain(|m| m.id != id);
            self.save(&k)?;
            drop(k);
            self.health.lock().unwrap().remove(id);
            self.disconnect(id).await;
        } else if d["test"].is_object() {
            // connects once, keeps nothing
            let mut m = Self::draft(&d["test"])?;
            Self::inspect(&mut m).await?;
            return Ok(json!({"tools": m.tools.len()}));
        } else if d["add"].is_object() {
            self.add(&d["add"]).await?;
        } else {
            let id = d["id"].as_str().unwrap_or("").to_owned();
            if d["probe"] == true {
                let mut m = self.find(&id).await?;
                let n = Self::inspect(&mut m).await;
                self.note(&id, &n);
                let n = n?;
                self.connections.lock().await.insert(id.clone(), (n, Instant::now()));
                self.change(&id, |x| x.tools = m.tools).await?;
            } else {
                self.change(&id, |m| {
                    if let Some(b) = d["enabled"].as_bool() {
                        m.enabled = b;
                    }
                    if let Some(l) = d["projects"].as_array() {
                        m.projects = l.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect();
                    }
                    if let Some(c) = m.tools.iter_mut().find(|c| d["tools"] == c.name.as_str()) {
                        if let Some(b) = d["enabled_tool"].as_bool() {
                            c.enabled = b;
                        }
                        if let Some(b) = d["ask"].as_bool() {
                            c.ask = Some(b);
                        }
                    }
                })
                .await?;
                if d["enabled"] == false {
                    self.disconnect(&id).await;
                }
            }
        }
        Ok(self.list().await)
    }

    async fn find(&self, id: &str) -> Result<ServerEntry, String> {
        self.store
            .lock()
            .await
            .servers
            .iter()
            .find(|m| m.id == id)
            .cloned()
            .ok_or_else(|| "This MCP server no longer exists".into())
    }

    async fn change(&self, id: &str, f: impl FnOnce(&mut ServerEntry)) -> Result<(), String> {
        let mut k = self.store.lock().await;
        f(k.servers.iter_mut().find(|m| m.id == id).ok_or("This MCP server no longer exists")?);
        self.save(&k)
    }

    /// A server as it was typed in, checked but not connected yet.
    fn draft(d: &Value) -> Result<ServerEntry, String> {
        let s = |k: &str| d[k].as_str().unwrap_or("").trim().to_owned();
        let name: String = s("name").chars().take(40).collect();
        if name.is_empty() {
            return Err("Give this MCP server a name".into());
        }
        let key = s("key");
        if key.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err("The key can't contain spaces".into());
        }
        let command = if d["command"].is_string() { split_command(&s("command"))? } else { vec![] };
        let kind = if command.is_empty() { "http" } else { "command" };
        if kind == "http" {
            check_url(&s("url"))?;
        }
        let env_vars = d["env"]
            .as_object()
            .map(|o| {
                o.iter()
                    .filter_map(|(k, v)| Some((k.trim().to_owned(), v.as_str()?.to_owned())))
                    .filter(|(k, _)| !k.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        Ok(ServerEntry {
            id: String::new(),
            name,
            kind: kind.into(),
            url: s("url"),
            command,
            key,
            env_vars,
            enabled: false,
            projects: vec![],
            tools: vec![],
        })
    }

    async fn add(&self, d: &Value) -> Result<(), String> {
        let mut m = Self::draft(d)?;
        let n = Self::inspect(&mut m).await?;
        let slug: String =
            m.name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let slug = slug.trim_matches('-').to_owned();
        let slug = if slug.is_empty() { "mcp".to_owned() } else { slug };
        let mut k = self.store.lock().await;
        m.id = (1..)
            .map(|i| if i == 1 { slug.clone() } else { format!("{slug}-{i}") })
            .find(|i| !k.servers.iter().any(|m| &m.id == i))
            .unwrap();
        m.enabled = true;
        let id = m.id.clone();
        k.servers.push(m);
        self.save(&k)?;
        drop(k);
        self.connections.lock().await.insert(id, (n, Instant::now()));
        Ok(())
    }

    /// Call an enabled tool. Both tool errors and connection errors return Err so the agent knows to change its approach.
    pub async fn call(
        &self,
        projects: Option<&str>,
        servers: &str,
        name: &str,
        input: Value,
    ) -> Result<String, String> {
        let m = self.find(servers).await?;
        if !applies_to(&m, projects) || !m.tools.iter().any(|c| c.name == name && c.enabled) {
            return Err("This tool is off".into());
        }
        let n = self.connection(&m).await?;
        self.health.lock().unwrap().entry(m.id.clone()).or_default().used = Some(now());
        let mut y = CallToolRequestParams::new(name.to_owned());
        if let Value::Object(o) = input {
            y = y.with_arguments(o);
        }
        let r = match tokio::time::timeout(CALL_TIMEOUT, n.call_tool(y)).await {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => {
                if n.is_closed() {
                    self.disconnect(servers).await;
                }
                return Err(clean_error(&e.to_string(), &m));
            }
            Err(_) => return Err("This tool didn't answer within two minutes".into()),
        };
        let mut t: String = r
            .content
            .iter()
            .filter_map(|c| match c {
                ContentBlock::Text(t) => Some(t.text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        if t.is_empty()
            && let Some(s) = &r.structured_content
        {
            t = s.to_string();
        }
        if t.len() > MAX_TEXT {
            let i = (0..=MAX_TEXT).rev().find(|i| t.is_char_boundary(*i)).unwrap();
            t.truncate(i);
        }
        if r.is_error == Some(true) { Err(clean_error(&t, &m)) } else { Ok(t) }
    }

    pub async fn close(&self) {
        self.connections.lock().await.clear();
    }
}

fn applies_to(m: &ServerEntry, projects: Option<&str>) -> bool {
    m.enabled && (m.projects.is_empty() || projects.is_some_and(|d| m.projects.iter().any(|x| x == d)))
}

/// A short error message, with any key that might be mixed in removed.
fn clean_error(e: &str, m: &ServerEntry) -> String {
    let mut t = e.to_owned();
    let url_secrets = reqwest::Url::parse(&m.url)
        .ok()
        .map(|u| u.query_pairs().map(|(_, v)| v.into_owned()).chain(u.query().map(str::to_owned)).collect::<Vec<_>>())
        .unwrap_or_default();
    for k in m.env_vars.values().chain([&m.key]).chain(&url_secrets).filter(|k| k.len() > 5) {
        t = t.replace(k.as_str(), "***");
    }
    let lower = t.to_lowercase();
    if lower.contains("401") || lower.contains("unauthorized") || lower.contains("auth required") {
        return "This MCP server needs a key, or the key is wrong".into();
    }
    if t.contains("error sending request") {
        return "Can't connect to this address".into();
    }
    format!("MCP error: {}", t.chars().take(300).collect::<String>())
}

/// Split a command line into parts like a shell, but without running it through a shell, so strange characters do not become another command.
fn split_command(s: &str) -> Result<Vec<String>, String> {
    let (mut l, mut x, mut quote, mut has) = (Vec::new(), String::new(), None, false);
    let mut c = s.chars();
    while let Some(k) = c.next() {
        match (k, quote) {
            ('\\', None | Some('"')) => {
                if let Some(n) = c.next() {
                    x.push(n);
                    has = true;
                }
            }
            ('"' | '\'', None) => {
                quote = Some(k);
                has = true;
            }
            (k, Some(n)) if k == n => quote = None,
            (k, None) if k.is_whitespace() => {
                if has {
                    l.push(std::mem::take(&mut x));
                    has = false;
                }
            }
            _ => {
                x.push(k);
                has = true;
            }
        }
    }
    if quote.is_some() {
        return Err("A quote in the command is not closed".into());
    }
    if has {
        l.push(x);
    }
    if let Some(d) = l.first_mut()
        && let Some(r) = d.strip_prefix("~/")
    {
        *d = crate::system::home().join(r).to_string_lossy().into_owned();
    }
    Ok(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_commands() {
        assert_eq!(
            split_command(r#"npx -y "name with spaces" 'a b' x\ y"#).unwrap(),
            ["npx", "-y", "name with spaces", "a b", "x y"]
        );
        assert_eq!(split_command("a; rm -rf b").unwrap(), ["a;", "rm", "-rf", "b"]);
        assert!(split_command("a \"b").is_err() && split_command("  ").unwrap().is_empty());
    }

    #[test]
    fn never_leaks_keys() {
        let m = ServerEntry {
            url: "https://x.dev/mcp?key=bimat123".into(),
            key: "khoarieng".into(),
            env_vars: [("K".to_owned(), "bienbimat".to_owned())].into(),
            ..Default::default()
        };
        let s = public_view(&m, &Health::default()).to_string() + &clean_error("hong khoarieng bienbimat bimat123", &m);
        assert!(!s.contains("bimat123") && !s.contains("khoarieng") && !s.contains("bienbimat"), "{s}");
    }

    #[test]
    fn a_tool_that_may_change_something_asks_unless_the_user_chose() {
        let tool = |t: Value| serde_json::from_value::<ToolEntry>(t).unwrap();
        assert!(tool(json!({"name": "a"})).asks_first() && !tool(json!({"name": "a", "read_only": true})).asks_first());
        assert!(tool(json!({"name": "a", "read_only": true, "ask": true})).asks_first());
        assert!(!tool(json!({"name": "a", "ask": false})).asks_first());
    }

    #[tokio::test]
    async fn never_asking_is_kept_from_an_older_file() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("mcp.json");
        let old = json!({"servers": [{"id": "x", "name": "X", "kind": "http", "enabled": true, "tools": [
            {"name": "write", "enabled": true, "no_ask": true}, {"name": "read", "read_only": true, "enabled": true, "no_ask": false}]}]});
        std::fs::write(&file, old.to_string()).unwrap();
        let mcp = Mcp::open(file.clone());
        let asks = |v: &Value| {
            v["servers"][0]["tools"].as_array().unwrap().iter().map(|t| t["ask"] == true).collect::<Vec<_>>()
        };
        assert_eq!(asks(&mcp.list().await), [false, false]);
        mcp.update(&json!({"id": "x", "tools": "read", "ask": true})).await.unwrap();
        assert_eq!(asks(&Mcp::open(file).list().await), [false, true]);
    }

    #[tokio::test]
    async fn a_test_that_fails_says_why_and_keeps_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let mcp = Mcp::open(folder.path().join("mcp.json"));
        let answer = mcp.update(&json!({"test": {"name": "X", "command": "no-such-program-here"}})).await;
        assert!(answer.unwrap_err().contains("no-such-program-here"));
        assert_eq!(mcp.list().await["servers"], json!([]));
    }

    #[test]
    fn checks_urls_and_projects() {
        assert!(check_url("https://a.dev/mcp").is_ok() && check_url("http://127.0.0.1:9/mcp").is_ok());
        assert!(check_url("http://a.dev/mcp").is_err() && check_url("file:///etc/passwd").is_err());
        let m = ServerEntry { enabled: true, projects: vec!["a".into()], ..Default::default() };
        assert!(
            applies_to(&m, Some("a"))
                && !applies_to(&m, Some("b"))
                && !applies_to(&m, None)
                && !applies_to(&ServerEntry { enabled: false, ..Default::default() }, None)
        );
    }
}
