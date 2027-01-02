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
use takeworks_video::Frame;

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
For Studio edits, read get_timeline first, pass its revision as base to edit_timeline and inspect get_frame. Use set_voice to enable narration before recording a silent video. Only call the jobs the video needs. TakeWorks refuses a job whose input is missing. \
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
    let instructions = |s: &str| json!({"type": "string", "description": s, "maxLength": 4000});
    vec![
        tool(
            "get_timeline",
            "Read the Studio revision, items with absolute frames and keys, available media and sounds. Frame numbers start at zero. Available once build_visuals is done; if the scenes are not read yet, call check_video first.",
            json!({"video":v()}),
            &["video"],
            true,
        ),
        tool(
            "get_frame",
            "Render a Studio frame as JPEG. Use a zero-based frame below the timeline length. Available once build_visuals is done; if the scenes are not read yet, call check_video first.",
            json!({"video":v(),"frame":{"type":"integer","minimum":0,"maximum":4294967295u32}}),
            &["video", "frame"],
            true,
        ),
        tool(
            "edit_timeline",
            r#"Apply one undoable batch using the revision from get_timeline as base. Examples: {"do":"key","id":"i3","at":90,"scale":1.2}, {"do":"add_text","words":"Hello","start":90,"length":60}, {"do":"set","ids":["i3"],"opacity":0.8}, {"do":"use","footage":"...","track":"layer","start":30}, {"do":"bleep","words":["secret"],"style":"tone"}, {"do":"blur_faces","ids":["i3"],"mode":"all"}. Times in frames. Read again after changes."#,
            json!({"video":v(),"base":{"type":"integer","minimum":0},"operations":{"type":"array","minItems":1,"maxItems":200,"items":{"type":"object","properties":{"do":{"type":"string"}},"required":["do"]}}}),
            &["video", "base", "operations"],
            false,
        ),
        tool("undo", "Undo the latest Studio timeline edit.", json!({"video":v()}), &["video"], false),
        tool("redo", "Redo the last undone Studio timeline edit.", json!({"video":v()}), &["video"], false),
        tool(
            "list_voices",
            "List voice IDs, engines (free local voice and ElevenLabs), readiness and local pack status for a language. Voices with paid=true need an ElevenLabs key the user adds in Settings; without one, engines tells how to turn it on.",
            json!({"language":{"enum":["vi","en"],"type":"string"}}),
            &["language"],
            true,
        ),
        tool(
            "install_voice",
            "Download the free local voice pack for the requested language. Check list_voices for readiness.",
            json!({"language":{"enum":["vi","en"],"type":"string"}}),
            &["language"],
            false,
        ),
        tool(
            "set_voice",
            "Change narration on a scripted video and resume. Use free for local Vietnamese, off for silence, or an ID from list_voices. Paid choices require approval inside TakeWorks.",
            json!({"video":v(),"id":{"type":"string","minLength":1}}),
            &["video", "id"],
            false,
        ),
        tool("list_music", "List music tracks and codes.", json!({}), &[], true),
        tool(
            "set_music",
            "Choose background music from list_music and resume.",
            json!({"video":v(),"code":{"type":"string","minLength":1}}),
            &["video", "code"],
            false,
        ),
        tool(
            "update_script",
            "Replace the complete script with lines and resume. Supply the last script as base to avoid overwriting edits.",
            json!({"video":v(),"script":{"type":"array","minItems":1,"items":{"type":"string","maxLength":400}},"base":{"type":"array","items":{"type":"string"}}}),
            &["video", "script", "base"],
            false,
        ),
        tool("list_templates", "List available template names and slugs.", json!({}), &[], true),
        tool(
            "apply_template",
            "Send a template to the video as a tagged message. The TakeWorks agent may work on it.",
            json!({"video":v(),"slug":{"type":"string","minLength":1}}),
            &["video", "slug"],
            false,
        ),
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
                "aspect_ratio": {"type": "string", "enum": Frame::ALL.map(Frame::ratio), "description": "Frame of the video. Default 9:16, or what the idea asks for."},
                "find_sources": {"type": "boolean", "description": "Research the web first. Leave out to let TakeWorks decide."},
                "voice": {"type": "boolean", "description": "false makes a video with text and music only. Default true."},
                "start": {"type": "boolean", "description": "false creates the video without doing anything yet. Default true."},
                "script": {"type": "array", "items": {"type": "string", "minLength": 1, "maxLength": 400}, "maxItems": 80, "description": "Exact narration or on-screen lines, in order. Kept word for word instead of being written by an agent."},
                "seconds": {"type": "number", "minimum": 5, "maximum": 600, "description": "Target length in seconds. For a silent video (voice=false) the spare time is spread over the pauses between lines."}
            }),
            &["idea"],
            false,
        ),
        tool(
            "add_footage",
            "Add a file on this computer to a video, a project or the whole library: a clip, picture or song, or a project's brand (logo-light, logo-dark, font-headline, font-text, font-code, reference). Give an absolute path to a normal file: links and folders are refused. A folder TakeWorks has not read before needs the person's yes in the app; pass a video so TakeWorks can ask them.",
            json!({
                "path": {"type": "string", "description": "Absolute path of a file on this computer", "maxLength": 4096},
                "video": v(),
                "project": {"type": "string", "description": "Project id from list_projects"},
                "role": {"type": "string", "enum": ["clip", "picture", "song", "logo-light", "logo-dark", "font-headline", "font-text", "font-code", "reference"], "description": "What the file is for. Left out, it follows from the file's kind and extension."}
            }),
            &["path"],
            false,
        ),
        tool(
            "use_recording",
            "Use a finished voice file on this computer as the narration of a built Vietnamese video. TakeWorks listens to it, matches it with the script lines and times the scenes to it.",
            json!({
                "video": v(),
                "path": {"type": "string", "description": "Absolute path of an audio or video file", "maxLength": 4096}
            }),
            &["video", "path"],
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
            "verify_video",
            "Run automated MP4 quality checks (streams, A/V drift, LUFS loudness, true-peak clipping, black/frozen frame ratios) on an exported video. Returns structured JSON and optionally the before/after comparison strip JPEG from a re-export.",
            json!({
                "video": v(),
                "target_lufs": {"type": "number", "description": "Target integrated loudness in LUFS (default -14.0)."},
                "lufs_tolerance": {"type": "number", "minimum": 0.1, "description": "Allowed +/- LUFS deviation (default 3.0)."},
                "max_true_peak_dbtp": {"type": "number", "description": "Clipping threshold in dBTP (default -1.0)."},
                "require_audio": {"type": "boolean", "description": "Fail instead of warn when no audio stream is present (default false)."},
                "include_strip": {"type": "boolean", "description": "Also return the before/after comparison strip JPEG if available (default false)."}
            }),
            &["video"],
            true,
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
        json!({"id": id, "title": p["name"], "status": status, "error": p["error"], "jobs": jobs, "seconds": p["duration"], "aspect_ratio":p["aspect"].as_str().and_then(Frame::from_code).unwrap_or(Frame::VERTICAL).ratio(), "language":p["language"].as_str().unwrap_or("vi"),"silent":p["silent"]==true,"by_hand":p["by_hand"]==true,"script": p["script"], "sources": p["sources"], "unsupported_lines": p["doubts"],
            "scenes": p["scenes"].as_array().map(|c| c.iter().map(|c| json!({"name": c["name"], "from": c["a"], "to": c["b"]})).collect::<Vec<_>>()), "messages": messages,
            "mp4": if status == "exported" { json!(format!("{}/{id}/{id}.mp4", self.videos_dir)) } else { Value::Null }, "open_in_app": format!("{}/#v/{id}", self.base_url)})
    }

    async fn run(&self, name: &str, d: Value, caller: &str) -> Result<Value, String> {
        match name {
            "get_timeline" | "get_frame" | "edit_timeline" | "verify_video" => {
                let (route, body) = match name {
                    "get_frame" => ("studio_frame", json!({"frame":d["frame"]})),
                    "edit_timeline" => ("studio_edit", json!({"base":d["base"],"commands":d["operations"]})),
                    "verify_video" => (
                        "studio_verify",
                        json!({
                            "target_lufs": d["target_lufs"],
                            "lufs_tolerance": d["lufs_tolerance"],
                            "max_true_peak_dbtp": d["max_true_peak_dbtp"],
                            "require_audio": d["require_audio"],
                            "include_strip": d["include_strip"],
                        }),
                    ),
                    _ => ("studio_timeline", json!({})),
                };
                self.api(&format!("{}/{route}", video_id(&d)?), Some(body)).await
            }
            "list_voices" | "install_voice" => {
                let item = match d["language"].as_str() {
                    Some("vi") => "vietnamese",
                    Some("en") => "english",
                    _ => return Err("Choose vi or en".into()),
                };
                if name == "install_voice" {
                    return self.api("setup", Some(json!({"item":item}))).await;
                }
                let mut answer = self.api(&format!("narrators/{item}"), None).await?;
                let english = item == "english";
                if let Some(voices) = answer["voices"].as_array_mut() {
                    for voice in voices {
                        voice["paid"] = json!(voice["machine"] != true);
                        if english && let Some(about) = voice["about"].as_str() {
                            voice["about"] = json!(takeworks_narration::about_in_english(about));
                        }
                    }
                }
                Ok(answer)
            }
            "list_templates" | "list_music" => {
                let route = if name == "list_music" { "music" } else { "templates" };
                let all = self.api(route, None).await?;
                Ok(Value::Array(
                    all.as_array()
                        .into_iter()
                        .flatten()
                        .map(|t| {
                            if route == "music" {
                                json!({"code":t["code"],"name":t["name"],"duration":t["duration"]})
                            } else {
                                json!({"slug":t["slug"],"name":t["name"]})
                            }
                        })
                        .collect(),
                ))
            }
            "set_voice" | "set_music" | "update_script" | "apply_template" | "undo" | "redo" => {
                let id = video_id(&d)?;
                let (route, body) = match name {
                    "set_voice" => ("narration", json!({"id":d["id"]})),
                    "set_music" => {
                        let code = d["code"].as_str().filter(|s| !s.is_empty()).ok_or("Missing track code")?;
                        ("music", json!({"code":code}))
                    }
                    "update_script" => {
                        if !d["base"].is_array()
                            || !d["script"].as_array().is_some_and(|lines| lines.iter().all(Value::is_string))
                        {
                            return Err("Supply script and base arrays".into());
                        }
                        ("script", json!({"script":d["script"],"base":d["base"]}))
                    }
                    "apply_template" => {
                        let slug = d["slug"].as_str().filter(|s| !s.is_empty()).ok_or("Missing template slug")?;
                        if !self
                            .api("templates", None)
                            .await?
                            .as_array()
                            .is_some_and(|l| l.iter().any(|t| t["slug"] == slug))
                        {
                            return Err("Unknown template".into());
                        }
                        ("message", json!({"text":format!("#{slug}")}))
                    }
                    _ => ("timeline", json!({"do":name})),
                };
                let video = self.api(&format!("{id}/{route}"), Some(body)).await?;
                Ok(self.summary(&video))
            }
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
            "add_footage" => {
                let path = d["path"].as_str().map(str::trim).filter(|path| !path.is_empty()).ok_or("path is empty")?;
                let mut v = json!({"path": path});
                if d["video"].as_str().is_some_and(|id| !id.is_empty()) {
                    v["video"] = json!(video_id(&d)?);
                }
                if let Some(project) = d["project"].as_str().filter(|project| !project.is_empty()) {
                    v["project"] = json!(project);
                }
                if let Some(role) = d["role"].as_str().filter(|role| !role.is_empty()) {
                    v["role"] = json!(role);
                }
                self.api("footage-path", Some(v)).await
            }
            "use_recording" => {
                let path = d["path"].as_str().map(str::trim).filter(|path| !path.is_empty()).ok_or("path is empty")?;
                let id = video_id(&d)?;
                let answer = self.api("use-recording", Some(json!({"video": id, "path": path}))).await?;
                Ok(self.summary(&answer))
            }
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
                if let Some(lines) = d["script"].as_array() {
                    let lines: Vec<&str> =
                        lines.iter().filter_map(Value::as_str).map(str::trim).filter(|line| !line.is_empty()).collect();
                    if !lines.is_empty() {
                        v["script"] = json!(lines);
                    }
                }
                if let Some(seconds) = d["seconds"].as_f64().filter(|seconds| (5.0..=600.0).contains(seconds)) {
                    v["seconds"] = json!(seconds);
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
            Ok(Value::String(data)) if r.name == "get_frame" => {
                CallToolResult::success(vec![ContentBlock::image(data, "image/jpeg")])
            }
            Ok(mut v) if r.name == "verify_video" => {
                let strip = v
                    .as_object_mut()
                    .and_then(|obj| obj.remove("strip_jpeg_base64"))
                    .and_then(|val| val.as_str().map(str::to_owned));
                let mut blocks = vec![ContentBlock::text(serde_json::to_string_pretty(&v).unwrap())];
                if let Some(data) = strip {
                    blocks.push(ContentBlock::image(data, "image/jpeg"));
                }
                CallToolResult::success(blocks)
            }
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
        assert_eq!(l.len(), 29);
        assert!(JOBS.iter().skip(1).all(|(_, t)| l.iter().any(|x| x.name == *t)));
        assert!(
            video_id(&json!({"video": "v-a-2"})).is_ok()
                && video_id(&json!({"video": "../x"})).is_err()
                && video_id(&json!({})).is_err()
        );
    }

    #[tokio::test]
    async fn studio_client_sees_images_and_sends_revisioned_commands() {
        use axum::{Json, Router, routing::post};
        use rmcp::{ServiceExt, transport::StreamableHttpClientTransport};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = Router::new()
            .route_service("/mcp", open(reqwest::Client::new(), port, String::new()))
            .route(
                "/api/create",
                post(|Json(body): Json<Value>| async move {
                    assert!(matches!(body["aspect"].as_str(), Some("9x18" | "18x9")));
                    Json(json!({"id":"demo","aspect":body["aspect"]}))
                }),
            )
            .route(
                "/api/demo/studio_frame",
                post(|Json(body): Json<Value>| async move {
                    assert_eq!(body, json!({"frame":30}));
                    Json(json!("/9j/2Q=="))
                }),
            )
            .route(
                "/api/demo/studio_edit",
                post(|Json(body): Json<Value>| async move {
                    assert_eq!(body, json!({"base":4,"commands":[{"do":"split","id":"i2","at":30}]}));
                    Json(json!("Done"))
                }),
            )
            .route(
                "/api/demo/studio_verify",
                post(|Json(body): Json<Value>| async move {
                    assert_eq!(body["include_strip"], json!(true));
                    Json(json!({"ok": true, "status": "pass", "warnings": [], "strip_jpeg_base64": "/9j/2Q=="}))
                }),
            )
            .route(
                "/api/demo/narration",
                post(|Json(body): Json<Value>| async move {
                    assert_eq!(body, json!({"id":"free"}));
                    Json(json!({"id":"demo","language":"vi","silent":false}))
                }),
            )
            .route(
                "/api/footage-path",
                post(|Json(body): Json<Value>| async move {
                    assert_eq!(body["path"], "/tmp/logo.svg");
                    assert_eq!(body["video"], "demo");
                    assert_eq!(body["role"], "logo-light");
                    Json(json!({"name": "logo-light.svg", "file": "a.svg"}))
                }),
            )
            .route(
                "/api/use-recording",
                post(|Json(body): Json<Value>| async move {
                    assert_eq!(body, json!({"video": "demo", "path": "/tmp/voice.m4a"}));
                    Json(json!({"id": "demo", "status": "working", "jobs": [], "steps": {}, "name": "Demo", "aspect": "9x16"}))
                }),
            )
            .route(
                "/api/narrators/english",
                axum::routing::get(|| async {
                    Json(json!({
                        "installed": true,
                        "engines": [
                            {"name": "kokoro", "ready": true, "paid": false},
                            {"name": "elevenlabs", "ready": false, "paid": true,
                                "why": "No API key. The user can add one in Settings."}
                        ],
                        "voices": [
                            {"id": "kokoro:af_heart", "name": "Heart", "about": "nữ, giọng Mỹ", "machine": true},
                            {"id": "JBFqnCBsd6RMkjVDRZzb", "name": "George", "about": "nam, giọng Mỹ", "machine": false}
                        ]
                    }))
                }),
            );
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let client =
            ().serve(StreamableHttpClientTransport::from_uri(format!("http://127.0.0.1:{port}/mcp"))).await.unwrap();
        let call = |name: &'static str, args: Value| {
            CallToolRequestParams::new(name).with_arguments(args.as_object().unwrap().clone())
        };
        for ratio in ["18:9", "9:18"] {
            let args = json!({"idea":"Test","aspect_ratio":ratio,"start":false});
            let video = client.call_tool(call("create_video", args)).await.unwrap();
            let reply: Value = serde_json::from_str(&video.content[0].as_text().unwrap().text).unwrap();
            assert_eq!(reply["aspect_ratio"], ratio);
        }
        let frame = client.call_tool(call("get_frame", json!({"video":"demo","frame":30}))).await.unwrap();
        assert_eq!(frame.content[0].as_image().unwrap().mime_type, "image/jpeg");
        let edit = client
            .call_tool(call(
                "edit_timeline",
                json!({"video":"demo","base":4,"operations":[{"do":"split","id":"i2","at":30}]}),
            ))
            .await
            .unwrap();
        assert!(edit.content[0].as_text().unwrap().text.contains("Done"));
        let voice = client.call_tool(call("set_voice", json!({"video":"demo","id":"free"}))).await.unwrap();
        let report: Value = serde_json::from_str(&voice.content[0].as_text().unwrap().text).unwrap();
        assert_eq!(report["silent"], false);
        let verified =
            client.call_tool(call("verify_video", json!({"video":"demo","include_strip":true}))).await.unwrap();
        let vjson: Value = serde_json::from_str(&verified.content[0].as_text().unwrap().text).unwrap();
        assert_eq!(vjson["ok"], true);
        assert!(vjson.get("strip_jpeg_base64").is_none(), "base64 blob is returned as an image content block");
        assert_eq!(verified.content[1].as_image().unwrap().mime_type, "image/jpeg");
        let listed = client.call_tool(call("list_voices", json!({"language":"en"}))).await.unwrap();
        let listed: Value = serde_json::from_str(&listed.content[0].as_text().unwrap().text).unwrap();
        assert_eq!(listed["engines"][1]["name"], "elevenlabs");
        assert_eq!(listed["engines"][1]["ready"], false);
        assert!(listed["engines"][1]["why"].as_str().is_some_and(|why| why.contains("Settings")));
        assert_eq!(listed["voices"][0]["paid"], false);
        assert_eq!(listed["voices"][0]["about"], "female, American");
        assert_eq!(listed["voices"][1]["paid"], true);
        assert_eq!(listed["voices"][1]["about"], "male, American");
        let added = client
            .call_tool(call("add_footage", json!({"path":"/tmp/logo.svg","video":"demo","role":"logo-light"})))
            .await
            .unwrap();
        assert!(added.content[0].as_text().unwrap().text.contains("logo-light.svg"));
        let recording =
            client.call_tool(call("use_recording", json!({"video":"demo","path":"/tmp/voice.m4a"}))).await.unwrap();
        assert!(recording.content[0].as_text().unwrap().text.contains("demo"));
        task.abort();
    }
}
