//! Plan quota of each agent and context of each video. Only asks and reads, costs none of the user's turns.
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const KEEP: Duration = Duration::from_secs(60);
const TIMEOUT: Duration = Duration::from_secs(20);

pub struct Quota {
    cache: Mutex<HashMap<String, (Instant, Value)>>,
    /// What each agent told last, also before the app was closed.
    last: Mutex<HashMap<String, Value>>,
    file: PathBuf,
    /// Several parts of a window ask at once: the agent's program starts only once.
    turns: [tokio::sync::Mutex<()>; 3],
}

fn nothing() -> Value {
    json!({"plan": null, "windows": []})
}

impl Quota {
    /// `file` keeps the last answers for the next start.
    pub fn open(file: PathBuf) -> Self {
        let last = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { cache: Mutex::default(), last: Mutex::new(last), file, turns: Default::default() }
    }

    /// What the agent told last, right away. Its limits may have started over since.
    pub fn last(&self, agent: &str) -> Value {
        self.last.lock().unwrap().get(agent).cloned().unwrap_or_else(nothing)
    }

    fn remember(&self, agent: &str, quota: &Value) {
        let mut last = self.last.lock().unwrap();
        if last.insert(agent.into(), quota.clone()).as_ref() != Some(quota) {
            // only a convenience for the next start, so a failed write is not worth an error
            let _ = takeworks_settings::write_private(&self.file, json!(*last).to_string().as_bytes());
        }
    }

    /// The quota of one agent. None: unknown name. If it cannot be read, an empty box, and the UI hides itself.
    pub async fn query(&self, agent: &str, fresh: bool) -> Option<Value> {
        let turn = ["codex", "claude", "agy"].iter().position(|known| *known == agent)?;
        let asked = Instant::now();
        let _turn = self.turns[turn].lock().await;
        if let Some((at, v)) = self.cache.lock().unwrap().get(agent)
            && (*at >= asked || !fresh && at.elapsed() < KEEP)
        {
            return Some(v.clone());
        }
        let v = match agent {
            "codex" => codex().await,
            "claude" => claude().await,
            _ => agy().await,
        };
        if let Some(v) = &v {
            self.remember(agent, v);
        }
        let v = v.unwrap_or_else(nothing);
        self.cache.lock().unwrap().insert(agent.into(), (Instant::now(), v.clone()));
        Some(v)
    }
}

/// Send a few JSON lines to a command, then wait for the reply line being looked for.
async fn ask_line(command: &str, args: &[&str], requests: &[Value], matches: impl Fn(&Value) -> bool) -> Option<Value> {
    let mut c = takeworks_agent::command(command, &crate::search_path::folders());
    c.args(args)
        .env("PATH", crate::search_path::folders())
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = c.spawn().ok()?;
    let (mut input, output) = (child.stdin.take()?, child.stdout.take()?);
    let work = async {
        for g in requests {
            input.write_all(format!("{g}\n").as_bytes()).await.ok()?;
        }
        let mut d = BufReader::new(output).lines();
        while let Ok(Some(l)) = d.next_line().await {
            if let Ok(x) = serde_json::from_str::<Value>(&l)
                && matches(&x)
            {
                return Some(x);
            }
        }
        None
    };
    tokio::time::timeout(TIMEOUT, work).await.ok().flatten()
}

fn window(name: &str, group: Option<&str>, matches: f64, at: &Value) -> Value {
    json!({"window": name, "group": group, "used": matches.clamp(0.0, 100.0), "resets_at": at})
}

async fn codex() -> Option<Value> {
    let requests = [
        json!({"id": 1, "method": "initialize", "params": {"clientInfo": {"name": "takeworks", "version": env!("CARGO_PKG_VERSION")}}}),
        json!({"method": "initialized"}),
        json!({"id": 2, "method": "account/rateLimits/read"}),
    ];
    parse_codex(&ask_line("codex", &["app-server"], &requests, |x| x["id"] == 2).await?)
}

fn parse_codex(x: &Value) -> Option<Value> {
    let r = x.pointer("/result/rateLimits")?;
    let k: Vec<Value> = ["primary", "secondary"]
        .iter()
        .filter_map(|k| {
            let w = &r[*k];
            Some(window(
                if w["windowDurationMins"].as_f64()? > 1440.0 { "week" } else { "5h" },
                None,
                w["usedPercent"].as_f64()?,
                &w["resetsAt"],
            ))
        })
        .collect();
    Some(json!({"plan": r["planType"], "windows": k}))
}

async fn claude() -> Option<Value> {
    let requests = [
        json!({"type": "control_request", "request_id": "a", "request": {"subtype": "initialize"}}),
        json!({"type": "control_request", "request_id": "b", "request": {"subtype": "get_usage"}}),
    ];
    let args = [
        "-p",
        "--setting-sources",
        "",
        "--strict-mcp-config",
        "--tools",
        "",
        "--no-session-persistence",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
    ];
    parse_claude(
        &ask_line("claude", &args, &requests, |x| x.pointer("/response/request_id").is_some_and(|i| i == "b")).await?,
    )
}

fn parse_claude(x: &Value) -> Option<Value> {
    let r = x.pointer("/response/response")?;
    let k: Vec<Value> = [("five_hour", "5h"), ("seven_day", "week")]
        .iter()
        .filter_map(|(k, name)| {
            let w = &r["rate_limits"][*k];
            Some(window(name, None, w["utilization"].as_f64()?, &w["resets_at"]))
        })
        .collect();
    Some(json!({"plan": r["subscription_type"], "windows": k}))
}

async fn agy() -> Option<Value> {
    let mut c = takeworks_agent::command("agy", &crate::search_path::folders());
    c.args(["usage", "--json"])
        .env("PATH", crate::search_path::folders())
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let o = tokio::time::timeout(TIMEOUT, c.output()).await.ok()?.ok()?;
    parse_agy(&serde_json::from_slice(&o.stdout).ok()?)
}

fn parse_agy(x: &Value) -> Option<Value> {
    let mut k = Vec::new();
    for g in x.pointer("/command/data/groups")?.as_array()? {
        for b in g["buckets"].as_array()? {
            let Some(child) = b["remaining_fraction"].as_f64() else { continue };
            k.push(window(
                if b["window"] == "weekly" { "week" } else { "5h" },
                g["name"].as_str(),
                (1.0 - child) * 100.0,
                &b["reset_time"],
            ));
        }
    }
    Some(json!({"plan": null, "windows": k}))
}

/// The tail of a log file, dropping the first line that was cut off.
fn tail(f: &Path, max: u64) -> Option<String> {
    let mut h = File::open(f).ok()?;
    let n = h.metadata().ok()?.len();
    let cut = n > max;
    if cut {
        h.seek(SeekFrom::Start(n - max)).ok()?;
    }
    let mut b = Vec::new();
    h.read_to_end(&mut b).ok()?;
    let s = String::from_utf8_lossy(&b).into_owned();
    Some(if cut { s.split_once('\n')?.1.to_owned() } else { s })
}

fn last<T>(s: &str, pick: impl Fn(&Value) -> Option<T>) -> Option<T> {
    s.lines().rev().find_map(|l| pick(&serde_json::from_str(l).ok()?))
}

/// Agent session context of one video: how much is used out of how much. None: no session yet or the agent does not say.
pub fn context(video: &Path) -> Option<Value> {
    let p: Value = serde_json::from_slice(&std::fs::read(video.join("app.json")).ok()?).ok()?;
    let session =
        p["session_id"].as_str().filter(|s| s.len() > 8 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))?;
    let agent = p["session_agent"].as_str().unwrap_or("claude");
    let (matches, total) = match agent {
        "codex" => codex_context(&tail(&codex_session(session)?, 4 << 20)?)?,
        "claude" => claude_context(&tail(&video.join("logs/claude.jsonl"), 8 << 20)?)?,
        _ => return None,
    };
    Some(json!({"agent": agent, "used": matches, "total": total}))
}

/// Codex stores each session at sessions/year/month/day/rollout-...-<id>.jsonl
fn codex_session(session: &str) -> Option<PathBuf> {
    let root = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::system::home().join(".codex"))
        .join("sessions");
    let child = |d: PathBuf| {
        let mut l: Vec<_> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect();
        l.sort_by(|a, b| b.cmp(a));
        l
    };
    child(root)
        .into_iter()
        .flat_map(child)
        .flat_map(child)
        .flat_map(child)
        .find(|f| f.to_string_lossy().ends_with(&format!("{session}.jsonl")))
}

fn codex_context(s: &str) -> Option<(u64, u64)> {
    last(s, |x| {
        let i = x.pointer("/payload/info")?;
        Some((i.pointer("/last_token_usage/total_tokens")?.as_u64()?, i["model_context_window"].as_u64()?))
    })
}

fn claude_context(s: &str) -> Option<(u64, u64)> {
    let total = last(s, |x| x["modelUsage"].as_object()?.values().filter_map(|m| m["contextWindow"].as_u64()).max())?;
    let matches = last(s, |x| {
        if x["type"] != "assistant" || !x["parent_tool_use_id"].is_null() {
            return None;
        }
        let u = x.pointer("/message/usage")?;
        Some(
            ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens", "output_tokens"]
                .iter()
                .filter_map(|k| u[*k].as_u64())
                .sum(),
        )
    })?;
    Some((matches, total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_all_three_agents() {
        let c = parse_codex(&json!({"id": 2, "result": {"rateLimits": {"planType": "plus", "primary": {"usedPercent": 34, "windowDurationMins": 300, "resetsAt": 9}, "secondary": null}}})).unwrap();
        assert_eq!(
            c,
            json!({"plan": "plus", "windows": [{"window": "5h", "group": null, "used": 34.0, "resets_at": 9}]})
        );
        let l = parse_claude(&json!({"response": {"response": {"subscription_type": "max", "rate_limits": {"five_hour": {"utilization": 22, "resets_at": "x"}, "seven_day": null}}}})).unwrap();
        assert_eq!(l["windows"].as_array().unwrap().len(), 1);
        let a = parse_agy(&json!({"command": {"data": {"groups": [{"name": "G", "buckets": [{"window": "weekly", "remaining_fraction": 0.75, "reset_time": "t"}, {"window": "5h"}]}]}}})).unwrap();
        assert_eq!(a["windows"], json!([{"window": "week", "group": "G", "used": 25.0, "resets_at": "t"}]));
        assert!(parse_codex(&json!({"id": 2, "error": {}})).is_none());
    }

    #[test]
    fn the_last_quota_survives_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("quota.json");
        let first = Quota::open(file.clone());
        assert_eq!(first.last("codex"), nothing());
        let told = json!({"plan": "plus", "windows": [{"window": "5h", "group": null, "used": 34.0, "resets_at": 9}]});
        first.remember("codex", &told);
        let later = Quota::open(file);
        assert_eq!((later.last("codex"), later.last("claude")), (told, nothing()));
    }

    #[test]
    fn context_uses_the_last_turn() {
        let s = "{\"payload\":{\"info\":{\"last_token_usage\":{\"total_tokens\":10},\"model_context_window\":100}}}\n{\"payload\":{\"info\":{\"last_token_usage\":{\"total_tokens\":40},\"model_context_window\":100}}}\nbroken";
        assert_eq!(codex_context(s), Some((40, 100)));
        let s = "{\"type\":\"assistant\",\"message\":{\"usage\":{\"input_tokens\":1,\"cache_read_input_tokens\":20,\"output_tokens\":4}}}\n{\"type\":\"assistant\",\"parent_tool_use_id\":\"a\",\"message\":{\"usage\":{\"input_tokens\":999}}}\n{\"type\":\"result\",\"modelUsage\":{\"m\":{\"contextWindow\":1000}}}";
        assert_eq!(claude_context(s), Some((25, 1000)));
    }
}
