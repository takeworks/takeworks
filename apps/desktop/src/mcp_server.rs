//! TakeWorks is an MCP server: Claude, Codex and other tools on this machine can ask the app to make videos. Off by default, turn it on in Settings.
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ListToolsResult, PaginatedRequestParams,
        ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
    },
    service::RequestContext,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use serde_json::{Value, json};
use std::sync::Arc;

pub type McpService = StreamableHttpService<Server, LocalSessionManager>;

#[derive(Clone)]
pub struct Server {
    client: reqwest::Client,
    base_url: String,
    videos_dir: String,
}

/// Only the web address that has the app open can call from a browser, strange pages cannot.
pub fn open(client: reqwest::Client, port: u16, videos_dir: String) -> McpService {
    let server = Server { client, base_url: format!("http://127.0.0.1:{port}"), videos_dir };
    let mut c = StreamableHttpServerConfig::default();
    c.legacy_session_mode = false;
    c.json_response = true;
    c.allowed_origins = vec![format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}")];
    StreamableHttpService::new(move || Ok(server.clone()), Default::default(), c)
}

const INSTRUCTIONS: &str = "TakeWorks turns an idea into a finished vertical video (MP4) on this computer. \
create_video starts the whole job and returns at once; making a video takes several minutes, so poll get_video every 30 seconds or so. \
To control each job yourself, call create_video with start=false, then find_sources, write_script, record_voice, build_visuals, check_video and export_video. \
Only call the jobs the video needs. TakeWorks refuses a job whose input is missing. \
If get_video returns waiting_for_user, the person must answer inside the TakeWorks app; you cannot answer for them.";

fn tool(name: &'static str, description: &'static str, input: Value, required: &[&str], read_only: bool) -> Tool {
    let Value::Object(s) =
        json!({"type": "object", "properties": input, "required": required, "additionalProperties": false})
    else {
        unreachable!()
    };
    Tool::new(name, description, Arc::new(s))
        .with_annotations(ToolAnnotations::new().read_only(read_only).destructive(false).open_world(false))
}

fn tools() -> Vec<Tool> {
    let v = || json!({"type": "string", "description": "Video id from list_videos or create_video"});
    let instructions = |s: &str| json!({"type": "string", "description": s, "maxLength": 2000});
    vec![
        tool("list_videos", "List the user's videos, newest first.", json!({}), &[], true),
        tool(
            "list_projects",
            "List the user's projects. A project keeps the look, voice and music of one channel.",
            json!({}),
            &[],
            true,
        ),
        tool(
            "get_video",
            "Get the state of a video: which jobs are done or running, script, sources, scenes, last messages, and the MP4 path once exported.",
            json!({"video": v()}),
            &["video"],
            true,
        ),
        tool(
            "create_video",
            "Create a video from an idea or a finished script. Returns its id at once and keeps working in the background.",
            json!({
                "idea": {"type": "string", "description": "What the video is about, in the language it should be in. May contain a full script.", "maxLength": 4000},
                "project": {"type": "string", "description": "Project id from list_projects"},
                "aspect_ratio": {"type": "string", "enum": ["9:16", "16:9", "1:1", "4:5", "3:4", "4:3"], "description": "Frame of the video. Default 9:16, or what the idea asks for."},
                "find_sources": {"type": "boolean", "description": "Research the web first. Leave out to let TakeWorks decide."},
                "voice": {"type": "boolean", "description": "false makes a video with text and music only. Default true."},
                "start": {"type": "boolean", "description": "false creates the video without doing anything yet. Default true."}
            }),
            &["idea"],
            false,
        ),
        tool(
            "send_message",
            "Tell the TakeWorks agent what to change in a video, in plain words. Works while it is still being made.",
            json!({"video": v(), "text": {"type": "string", "maxLength": 4000}}),
            &["video", "text"],
            false,
        ),
        tool(
            "find_sources",
            "Research the video's topic on the web and save the passages found.",
            json!({"video": v(), "instructions": instructions("What to look for")}),
            &["video"],
            false,
        ),
        tool(
            "write_script",
            "Write or rewrite the narration, then check it against the sources if there are any. Later jobs must be redone.",
            json!({"video": v(), "instructions": instructions("What to change or keep")}),
            &["video"],
            false,
        ),
        tool(
            "record_voice",
            "Record the narration and mix the music. Needs a script. If the voice costs credits, the user is asked in the app first.",
            json!({"video": v()}),
            &["video"],
            false,
        ),
        tool(
            "build_visuals",
            "Design and animate every scene. Needs the voice. Takes several minutes.",
            json!({"video": v(), "instructions": instructions("Look or scenes to aim for")}),
            &["video"],
            false,
        ),
        tool(
            "check_video",
            "Look at every scene for cut-off text, overlaps and numbers the narration never says, and fix them. Needs the visuals.",
            json!({"video": v()}),
            &["video"],
            false,
        ),
        tool(
            "export_video",
            "Export the MP4 in the video's own frame size. Needs a checked video.",
            json!({"video": v()}),
            &["video"],
            false,
        ),
        tool(
            "stop_video",
            "Stop the work running on a video. What is finished stays.",
            json!({"video": v()}),
            &["video"],
            false,
        ),
        tool("resume_video", "Continue a stopped video from where it was.", json!({"video": v()}), &["video"], false),
    ]
}

fn video_id(d: &Value) -> Result<&str, String> {
    d["video"]
        .as_str()
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .ok_or_else(|| "video must be an id from list_videos".into())
}

const JOBS: [(&str, &str); 7] = [
    ("transcribe", "transcribe"),
    ("sources", "find_sources"),
    ("script", "write_script"),
    ("voice", "record_voice"),
    ("visuals", "build_visuals"),
    ("check", "check_video"),
    ("export", "export_video"),
];

impl Server {
    async fn api(&self, u: &str, d: Option<Value>) -> Result<Value, String> {
        let u = format!("{}/api/{u}", self.base_url);
        let y = match d {
            None => self.client.get(u),
            Some(d) => {
                self.client.post(u).header("X-SK", "1").header("Content-Type", "application/json").body(d.to_string())
            }
        };
        let t = y.send().await.map_err(|_| "TakeWorks is not ready yet".to_owned())?;
        let ok = t.status().is_success();
        let v: Value = serde_json::from_slice(&t.bytes().await.map_err(|e| e.to_string())?)
            .map_err(|_| "TakeWorks sent an unreadable answer".to_owned())?;
        if ok { Ok(v) } else { Err(v["error"].as_str().unwrap_or("TakeWorks refused this").to_owned()) }
    }

    async fn run_job(&self, d: &Value, k: &str) -> Result<Value, String> {
        let p = self
            .api(
                &format!("{}/steps", video_id(d)?),
                Some(json!({"steps": k, "instructions": d["instructions"].as_str().unwrap_or("")})),
            )
            .await?;
        Ok(self.summary(&p))
    }

    /// What an agent needs to know about a video, without the internal fields.
    fn summary(&self, p: &Value) -> Value {
        let id = p["id"].as_str().unwrap_or("");
        let jobs: Vec<_> = JOBS
            .iter()
            .filter_map(|(k, name)| {
                let b = p["steps"].get(*k)?;
                let st = match b["st"].as_str()? {
                    "done" => "done",
                    "running" => "running",
                    "stopped" => "stopped",
                    _ => return None,
                };
                let now = b["jobs"].as_array().and_then(|v| v.last()).map(|v| v[0].clone());
                Some(json!({"job": name, "state": st, "now": if st == "running" { now } else { None }}))
            })
            .collect();
        let waiting = !p["waiting"].is_null() || p["request"].is_object();
        let status = if p["error"].is_string() {
            "failed"
        } else if waiting {
            "waiting_for_user"
        } else if p["running"] == true {
            "working"
        } else if p["steps"]["export"]["st"] == "done" {
            "exported"
        } else if p["steps"]["check"]["st"] == "done" {
            "ready_to_export"
        } else {
            "idle"
        };
        let messages: Vec<_> = p["messages"]
            .as_array()
            .map(|t| {
                t.iter()
                    .rev()
                    .take(4)
                    .rev()
                    .map(|m| json!({"from": if m["me"].is_null() { "agent" } else { "user" }, "text": m["text"]}))
                    .collect()
            })
            .unwrap_or_default();
        json!({"id": id, "title": p["name"], "status": status, "error": p["error"], "jobs": jobs, "seconds": p["duration"], "script": p["script"], "sources": p["sources"], "unsupported_lines": p["doubts"],
            "scenes": p["scenes"].as_array().map(|c| c.iter().map(|c| json!({"name": c["name"], "from": c["a"], "to": c["b"]})).collect::<Vec<_>>()), "messages": messages,
            "mp4": if status == "exported" { json!(format!("{}/{id}/{id}.mp4", self.videos_dir)) } else { Value::Null }, "open_in_app": format!("{}/#v/{id}", self.base_url)})
    }

    async fn run(&self, name: &str, d: Value, caller: &str) -> Result<Value, String> {
        match name {
            "list_videos" => {
                let mut l = self.api("videos", None).await?.as_array().cloned().unwrap_or_default();
                l.sort_by(|a, b| {
                    b["created"].as_f64().partial_cmp(&a["created"].as_f64()).unwrap_or(std::cmp::Ordering::Equal)
                });
                Ok(json!(l.iter().map(|p| json!({"id": p["id"], "title": p["name"], "seconds": p["duration"], "working": p["running"], "project": p["project"]})).collect::<Vec<_>>()))
            }
            "list_projects" => Ok(json!(
                self.api("projects", None)
                    .await?
                    .as_array()
                    .map(|l| l.iter().map(|x| json!({"id": x["id"], "name": x["name"]})).collect::<Vec<_>>())
                    .unwrap_or_default()
            )),
            "get_video" => Ok(self.summary(&self.api(video_id(&d)?, None).await?)),
            "create_video" => {
                let y = d["idea"].as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or("idea is empty")?;
                let mut v = json!({"idea": y, "mode": "together", "project": d["project"], "outside": caller, "running": d["start"] != false});
                if let Some(k) = d["aspect_ratio"].as_str() {
                    v["aspect"] = json!(k.replace(':', "x"));
                }
                if d["find_sources"].is_boolean() || d["voice"].is_boolean() {
                    v["choices"] =
                        json!({"find_sources_tool": d["find_sources"] != false, "voice": d["voice"] != false});
                }
                Ok(self.summary(&self.api("create", Some(v)).await?))
            }
            "send_message" => {
                Ok(self
                    .summary(&self.api(&format!("{}/message", video_id(&d)?), Some(json!({"text": d["text"]}))).await?))
            }
            "stop_video" => Ok(self.summary(&self.api(&format!("{}/stop", video_id(&d)?), Some(json!({}))).await?)),
            "resume_video" => Ok(self.summary(&self.api(&format!("{}/next", video_id(&d)?), Some(json!({}))).await?)),
            _ => match JOBS.iter().find(|(k, t)| *t == name && *k != "transcribe") {
                Some((k, _)) => self.run_job(&d, k).await,
                None => Err("No such tool".into()),
            },
        }
    }
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        let mut c =
            ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_instructions(INSTRUCTIONS);
        c.server_info.name = "takeworks".into();
        c.server_info.version = env!("CARGO_PKG_VERSION").into();
        c
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(tools()))
    }

    async fn call_tool(
        &self,
        r: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let d = Value::Object(r.arguments.unwrap_or_default());
        Ok(match self.run(&r.name, d, "MCP").await {
            Ok(v) => CallToolResult::success(vec![ContentBlock::text(serde_json::to_string_pretty(&v).unwrap())]),
            Err(e) => CallToolResult::error(vec![ContentBlock::text(e)]),
        }
        .into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_are_valid() {
        let l = tools();
        assert_eq!(l.len(), 13);
        assert!(JOBS.iter().skip(1).all(|(_, t)| l.iter().any(|x| x.name == *t)));
        assert!(
            video_id(&json!({"video": "v-a-2"})).is_ok()
                && video_id(&json!({"video": "../x"})).is_err()
                && video_id(&json!({})).is_err()
        );
    }
}
