//! Builds videos from built-in fill-in skills (`fields.json` + `page.html` + `values.json`).
//!
//! Works without any agent installed, and is also invoked when an agent fills the same JSON fields
//! after `#SkillName` in chat.

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::Duration,
};

use serde_json::{Map, Value, json};
use takeworks_agent::turn::Inbox;
use takeworks_cutout::{Cutout, Options as CutoutOptions, cut_out};
use takeworks_library::{
    ChosenTemplate, Field, FieldKind, Footage, FootageKind, Library, VideoRef, probe, validate_values,
};
use takeworks_programs::{Error as ProgramError, Run, Stop, arguments};
use takeworks_sound::{Mix, mix};
use takeworks_video::{Clip, Frame, MusicChoice, Scene, Score, StepName, Steps, Waiting};
use tokio::sync::Notify;

use super::{
    ByHand, Maker, Question, rewind,
    voice::{copy_folder, listenable},
    write_json,
};
use crate::{Desk, Error, Result, answer, crew::Turn, error::STOPPED, production::json_of, work::busy};

/// File storing the validated fill-in inputs inside a video's folder.
pub(crate) const VALUES_FILE: &str = "values.json";
/// Maximum side for prepared tile photos.
const TILE_PHOTO_MAX: u32 = 480;
/// Maximum side for prepared tile video clips.
const TILE_VIDEO_MAX: u32 = 360;
/// Longest duration prepared per tile video clip (tiles switch every 0.5–1.5s).
const TILE_VIDEO_SECONDS: f64 = 3.5;
/// Maximum tile files prepared for one wall (keeps preparation and export fast).
const MAX_TILE_FILES: usize = 48;
/// Frame rate of fill-in pages.
const FPS: u32 = 30;

/// Request to create a video from a built-in fill-in skill without an agent.
#[derive(Debug, Clone)]
pub struct FillIn {
    /// Built-in skill slug (such as `"memory-wall"`).
    pub skill: String,
    /// Raw field values to validate against `fields.json`.
    pub values: Map<String, Value>,
    /// Optional project id.
    pub project: Option<String>,
    /// Optional display title override.
    pub title: Option<String>,
}

/// One resolved main clip selection with optional trim range.
#[derive(Debug, Clone)]
struct MainSelection {
    footage: Footage,
    source: PathBuf,
    from: f64,
    to: Option<f64>,
}

/// The old page shows files that are replaced now. When that is stopped or the app is killed, there is no video until it
/// is built again.
fn forget_page(web: &Path) -> Result<()> {
    match fs::remove_file(web.join("index.html")) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Prepared tile entry written into `window.__FILL__`.
#[derive(Debug, Clone)]
struct PreparedTile {
    clip: Clip,
    kind: FootageKind,
    src: String,
    frames_dir: Option<String>,
    frames: u32,
    seconds: f64,
}

impl Desk {
    /// Creates a video from a built-in fill-in skill without an agent, validates its values,
    /// writes `values.json`, and starts building the page in the background.
    pub async fn create_fill_in(self: &Arc<Self>, new: FillIn) -> Result<Maker> {
        let desk = self.clone();
        let skill_slug = new.skill.clone();
        let raw_values = new.values.clone();
        let project = new.project.clone();
        let title_override = new.title.clone();

        let (template, checked, frame, title, length) = busy(move |_| {
            let page = desk.library.built_in_page(&skill_slug);
            let fields = desk.library.built_in_fields(&skill_slug)?;
            let (Some(_), Some(fields)) = (page, fields) else {
                return Err(Error::Refused("That skill cannot be filled in directly"));
            };
            let template =
                desk.library.template(&skill_slug)?.ok_or(Error::Refused("That skill cannot be filled in directly"))?;
            let checked = validate_values(&fields, &raw_values).map_err(Error::Step)?;
            desk.library.scan_folders()?;
            let scope = VideoRef { id: "", project: project.as_deref() };
            validate_resolved_media(&desk.library, scope, &fields, &checked)?;

            let frame_code = checked.get("frame").and_then(Value::as_str).unwrap_or("9x16");
            let frame = Frame::from_code(frame_code).ok_or(Error::Refused("That frame isn't available"))?;
            let length = checked.get("length").and_then(Value::as_f64).unwrap_or(12.0);
            let lang = desk.crew.language();
            let skill_label = if lang == takeworks_video::Language::English {
                template
                    .english
                    .as_ref()
                    .and_then(|e| e.get("name")?.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&template.name)
            } else {
                &template.name
            };
            let title = title_override
                .filter(|t| !t.trim().is_empty())
                .or_else(|| {
                    checked
                        .get("title")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                        .map(str::to_owned)
                })
                .or_else(|| {
                    checked.get("year").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(|y| {
                        if y.to_lowercase().contains(&skill_label.to_lowercase()) {
                            y.to_owned()
                        } else {
                            format!("{skill_label} {y}")
                        }
                    })
                })
                .unwrap_or_else(|| skill_label.to_owned());
            Ok((template, checked, frame, title, length))
        })
        .await?;

        let maker = self
            .create_by_hand(ByHand { title: Some(title), aspect: Some(frame.code.to_owned()), project: new.project })
            .await?;
        let folder = maker.production.folder();
        write_json(&folder.join(VALUES_FILE), &Value::Object(checked))?;
        let chosen = ChosenTemplate::from(&template);
        let seed = deterministic_seed(maker.production.id());
        maker.production.change(|video| {
            video.fill_in_skill = Some(template.slug.clone());
            video.timeline = takeworks_video::StoredTimeline::default();
            video.templates = vec![chosen];
            video.duration = length;
            video.silent = true;
            video.score = Some(Score { seed, mood: Some("warm".into()), ..Score::default() });
        });
        maker.start_fill_in();
        Ok(maker)
    }
}

impl Maker {
    /// Reads `values.json` for a fill-in video, if present.
    pub fn fill_in_values(&self) -> Result<Option<Value>> {
        let path = self.production.folder().join(VALUES_FILE);
        if !path.is_file() {
            return Ok(None);
        }
        let bytes = fs::read(path)?;
        let value: Value = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
        Ok(Some(value))
    }

    /// Validates updated values for a fill-in video, saves `values.json`, and rebuilds the page.
    pub async fn update_fill_in(&self, raw_values: Map<String, Value>) -> Result<()> {
        if self.production.is_running() {
            return Err(Error::Refused("Wait for the current step to finish, or press Stop"));
        }
        let (slug, video_id, project) =
            self.production.read(|v| (v.fill_in_skill.clone(), v.id.clone(), v.project.clone()));
        let Some(slug) = slug else {
            return Err(Error::Refused("This video is not a fill-in skill"));
        };
        let library = self.desk.library.clone();
        let (checked, frame, length) = busy(move |_| {
            let fields =
                library.built_in_fields(&slug)?.ok_or(Error::Refused("That skill cannot be filled in directly"))?;
            let checked = validate_values(&fields, &raw_values).map_err(Error::Step)?;
            library.scan_folders()?;
            let scope = VideoRef { id: &video_id, project: project.as_deref() };
            validate_resolved_media(&library, scope, &fields, &checked)?;
            let frame_code = checked.get("frame").and_then(Value::as_str).unwrap_or("9x16");
            let frame = Frame::from_code(frame_code).ok_or(Error::Refused("That frame isn't available"))?;
            let length = checked.get("length").and_then(Value::as_f64).unwrap_or(12.0);
            Ok((checked, frame, length))
        })
        .await?;

        write_json(&self.production.folder().join(VALUES_FILE), &Value::Object(checked))?;
        self.production.change(|video| {
            video.aspect = Some(frame.code.to_owned());
            video.duration = length;
            video.error = None;
            video.steps.reset([StepName::Export]);
        });
        self.start_fill_in();
        Ok(())
    }

    /// Runs the fill-in page builder as a cancellable background job on this video.
    pub fn start_fill_in(&self) {
        let Some(stop) = self.production.claim() else { return };
        let maker = self.clone();
        tokio::spawn(async move { maker.run_fill_in(stop).await });
    }

    async fn run_fill_in(&self, stop: Arc<Notify>) {
        self.production.begin("Building from skill");
        let done = tokio::select! {
            biased;
            () = stop.notified() => None,
            done = self.build_fill_in() => Some(done),
        };
        match done {
            None => self.production.give_up(STOPPED),
            Some(Err(e)) => self.production.failed(&e),
            Some(Ok(())) => {
                self.production.change(|video| {
                    video.editing = None;
                    video.error = None;
                });
                self.production.quiet();
            }
        }
        self.production.release_unless(|_| false);
    }

    /// Returns the built-in fill-in skill slug if any chosen template of this video is one.
    /// A video that was told and drawn with it, before the skill had fields, stays what it is.
    pub(super) fn fill_in_skill_from_templates(&self) -> Result<Option<String>> {
        if self.production.read(|v| v.fill_in_skill.is_none() && !(v.script.is_empty() && v.scenes.is_empty())) {
            return Ok(None);
        }
        let slugs: Vec<String> = self.production.read(|v| v.templates.iter().map(|t| t.slug.clone()).collect());
        for slug in slugs.into_iter().rev() {
            if self.desk.library.built_in_page(&slug).is_some() {
                return Ok(Some(slug));
            }
        }
        Ok(None)
    }

    /// Invoked from `Maker::plan()` when `#Memory wall` or `#Rewind` is used in chat.
    /// Asks the agent for JSON values matching `fields.json`, validates them, and builds the exact
    /// same page as the no-agent form.
    pub(super) async fn plan_fill_in(&self, slug: &str) -> Result<()> {
        let fields = self
            .desk
            .library
            .built_in_fields(slug)?
            .ok_or(Error::Refused("That skill cannot be filled in directly"))?;
        if slug == "rewind" {
            return self.plan_rewind(&fields).await;
        }
        let request = self.full_request().await?;
        let (video_id, project) = self.production.read(|v| (v.id.clone(), v.project.clone()));
        let library = self.desk.library.clone();
        let inventory = busy(move |_| {
            library.scan_folders()?;
            let scope = VideoRef { id: &video_id, project: project.as_deref() };
            let folders: Vec<Value> = library
                .linked_folders()?
                .into_iter()
                .map(|f| json!({ "id": f.id, "name": f.name }))
                .collect();
            let files: Vec<Value> = library
                .footage_for(scope)?
                .into_iter()
                .take(80)
                .map(|f| json!({ "id": f.id, "name": f.name, "kind": f.kind, "folder": f.folder, "seconds": f.seconds, "taken": f.taken }))
                .collect();
            let songs: Vec<Value> = library
                .tracks()?
                .into_iter()
                .map(|t| json!({ "code": t.code, "name": t.name }))
                .collect();
            Ok(json!({ "folders": folders, "files": files, "songs": songs }))
        })
        .await?;

        let prompt = format!(
            "You are filling JSON inputs for the built-in skill \"{slug}\".\n\
             Never write HTML. Return ONLY one JSON object.\n\
             Fields schema:\n{}\n\n\
             User's available folders, files, and songs:\n{}\n\n\
             User's request:\n{request}\n\n\
             Rules:\n\
             - Output either {{\"values\": {{...}}}} when you have enough inputs, or {{\"ask\": \"short plain question\"}} if required files/folder are missing.\n\
             - For `tiles`, you may pass {{\"folder\": \"<folder id or name>\"}} or a list of at least 6 file ids.\n\
             - For `main_clip`, pass a video/image file id or {{\"id\": \"...\", \"from\": 8, \"to\": 20}} if the user gave seconds; omit if none.\n\
             - NEVER pick a song from `songs` unless the user explicitly asked for that song by name; leave `music` empty so the app composes music.\n",
            serde_json::to_string_pretty(&fields).unwrap_or_default(),
            serde_json::to_string(&inventory).unwrap_or_default(),
        );

        let answer = self.ask_if_possible(Question::short(120), &prompt).await;
        if let Some(ask) = answer.get("ask").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            self.production.change(|video| video.waiting = Some(Waiting::Start));
            self.say(ask.to_owned());
            return Ok(());
        }
        let Some(raw) = answer.get("values").and_then(Value::as_object).cloned() else {
            self.production.change(|video| video.waiting = Some(Waiting::Start));
            self.say("Pick a folder or at least 6 photos or clips with @ to build this Memory wall.".to_owned());
            return Ok(());
        };
        let checked = match validate_values(&fields, &raw) {
            Ok(v) => v,
            Err(reason) => {
                self.production.change(|video| video.waiting = Some(Waiting::Start));
                self.say(reason);
                return Ok(());
            }
        };
        let (video_id, project) = self.production.read(|v| (v.id.clone(), v.project.clone()));
        let library = self.desk.library.clone();
        let checked_clone = checked.clone();
        let fields_clone = fields.clone();
        let media_check = busy(move |_| {
            let scope = VideoRef { id: &video_id, project: project.as_deref() };
            validate_resolved_media(&library, scope, &fields_clone, &checked_clone)
        })
        .await;
        if let Err(err) = media_check {
            self.production.change(|video| video.waiting = Some(Waiting::Start));
            self.say(err.to_string());
            return Ok(());
        }

        let frame_code = checked.get("frame").and_then(Value::as_str).unwrap_or("9x16").to_owned();
        let length = checked.get("length").and_then(Value::as_f64).unwrap_or(12.0);
        write_json(&self.production.folder().join(VALUES_FILE), &Value::Object(checked))?;
        let seed = deterministic_seed(self.production.id());
        self.production.change(|video| {
            video.fill_in_skill = Some(slug.to_owned());
            video.aspect = Some(frame_code);
            video.duration = length;
            video.silent = true;
            video.by_hand = true;
            video.tools_chosen = true;
            video.steps = Steps::new([StepName::Export]);
            video.score = Some(Score { seed, mood: Some("warm".into()), ..Score::default() });
        });
        self.build_fill_in().await?;
        self.say("Memory wall is ready to preview and export.".to_owned());
        Ok(())
    }

    /// Agent path for `#Rewind`: builds labelled contact sheet(s) in a temporary read-only folder so
    /// the agent can see every photo and clip, then fills only `values.json` (chapters & headings).
    async fn plan_rewind(&self, fields: &[Field]) -> Result<()> {
        let request = self.full_request().await?;
        let (video_id, project) = self.production.read(|v| (v.id.clone(), v.project.clone()));
        let library = self.desk.library.clone();
        let req_lower = request.to_lowercase();

        self.production.step("Reading your photos and clips");
        let (candidate_files, fallback_folder, songs_json, folder_hint) = busy(move |_| {
            library.scan_folders()?;
            let scope = VideoRef { id: &video_id, project: project.as_deref() };
            let folders = library.linked_folders()?;
            let all = library.footage_for(scope)?;

            let matched_folder = folders
                .iter()
                .find(|f| !f.name.is_empty() && req_lower.contains(&f.name.to_lowercase()))
                .or_else(|| if folders.len() == 1 { folders.first() } else { None })
                .cloned();

            let mut files: Vec<Footage> = if let Some(ref folder) = matched_folder {
                all.iter()
                    .filter(|f| f.folder == folder.id && matches!(f.kind, FootageKind::Image | FootageKind::Video))
                    .cloned()
                    .collect()
            } else {
                all.iter().filter(|f| matches!(f.kind, FootageKind::Image | FootageKind::Video)).cloned().collect()
            };
            rewind::sort_chronological(&mut files);

            let fallback = if let Some(ref folder) = matched_folder {
                Some(json!({ "folder": folder.id }))
            } else if !files.is_empty() {
                Some(Value::Array(files.iter().map(|f| Value::String(f.id.clone())).collect()))
            } else {
                None
            };
            let hint = matched_folder.map(|f| json!({ "id": f.id, "name": f.name }));
            let songs: Vec<Value> =
                library.tracks()?.into_iter().map(|t| json!({ "code": t.code, "name": t.name })).collect();
            Ok((files, fallback, songs, hint))
        })
        .await?;

        if candidate_files.len() < 8 {
            self.production.change(|video| video.waiting = Some(Waiting::Start));
            self.say("Pick a folder or at least 8 photos or clips with @ to make a Rewind.".to_owned());
            return Ok(());
        }

        let shown: Vec<Footage> = if candidate_files.len() > rewind::MAX_AGENT_FILES {
            let total = candidate_files.len();
            let last = total - 1;
            let limit = rewind::MAX_AGENT_FILES;
            (0..limit).map(|i| candidate_files[i * last / (limit - 1)].clone()).collect()
        } else {
            candidate_files.clone()
        };

        let sheets_dir = tempfile::tempdir()?;
        let out_path = sheets_dir.path().to_path_buf();
        let shown_for_sheets = shown.clone();
        let library_sheets = self.desk.library.clone();
        let sheet_names =
            busy(move |stop| rewind::build_contact_sheets(&library_sheets, &shown_for_sheets, &out_path, stop)).await?;

        let file_table: Vec<String> = shown
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let kind = if f.kind == FootageKind::Video { "video" } else { "photo" };
                let taken = f.taken.as_deref().unwrap_or("undated");
                format!("[{}] id=\"{}\" name=\"{}\" kind={} date={}", i + 1, f.id, f.name, kind, taken)
            })
            .collect();

        let prompt = format!(
            "You are filling JSON inputs for the built-in Rewind skill.\n\
             Never write HTML and never edit any files. Return ONLY one JSON object.\n\n\
             Step 1: Open and inspect EVERY contact sheet image in this folder with your file reading tool: {}.\n\
             Each cell has its number [1], [2], ... in the top-left corner matching the list below.\n\n\
             Files (already sorted by date, undated files last by name):\n{}\n\n\
             Folder reference (if any): {}\n\
             Available songs (ONLY pick if user explicitly asked for one by name): {}\n\n\
             Fields schema:\n{}\n\n\
             User's request:\n{request}\n\n\
             Strict rules:\n\
             - Return ONLY {{\"values\": {{...}}}} (or {{\"ask\": \"short question\"}} only if impossible).\n\
             - Build 4 to 8 chapters in chronological order. Each chapter has:\n\
               - `heading`: a short one-line title (1 to 3 words), grounded ONLY in the dates, what the user wrote, or what is plainly visible in those pictures (e.g. \"Mountains\", \"Cafe Morning\", \"City Night\", \"April\").\n\
               - `files`: 2 to 4 unique file ids from the list above (NEVER repeat a file id across chapters).\n\
             - NEVER invent names of people, specific cities/countries/landmarks you cannot verify from the photos or user text, fake dates, or achievements the user did not state.\n\
             - Keep `folder` set to the folder reference (or list of file ids), set `year` from the user request or dates (default \"2026\"), keep `frame` (\"9x16\", \"16x9\", \"9x18\" or \"18x9\") and `length` (18 to 60, default 35).\n\
             - Leave `music` omitted unless the user explicitly named a song from the list.\n",
            sheet_names.join(", "),
            file_table.join("\n"),
            folder_hint.map_or_else(|| "none".into(), |v| json!({ "folder": v["id"] }).to_string()),
            serde_json::to_string(&songs_json).unwrap_or_default(),
            serde_json::to_string_pretty(fields).unwrap_or_default(),
        );

        self.production.step("Looking at your photos to build chapters");
        let agent = self.agent()?;
        let turn = Turn {
            effort: if agent == takeworks_settings::AgentId::Claude { String::new() } else { "low".into() },
            folder: Some(sheets_dir.path().to_path_buf()),
            may_edit: false,
            patience: Duration::from_secs(240),
            ..Turn::new(agent)
        };
        let reply = self.turn(turn, &prompt, None, &Inbox::default(), &mut |_| ()).await?.text;
        self.log("rewind-fill", &reply);
        let answer = answer::object(&reply).unwrap_or_default();

        if let Some(ask) = answer.get("ask").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            self.production.change(|video| video.waiting = Some(Waiting::Start));
            self.say(ask.to_owned());
            return Ok(());
        }
        let mut raw = match answer.get("values").and_then(Value::as_object).cloned() {
            Some(v) => v,
            None if answer.contains_key("chapters") => answer,
            None => {
                self.production.change(|video| video.waiting = Some(Waiting::Start));
                self.say(
                    "Could not read chapters from the agent reply. Try again or use Rewind without an agent."
                        .to_owned(),
                );
                return Ok(());
            }
        };
        rewind::normalize_agent_rewind(&mut raw, fallback_folder.as_ref());

        let checked = match validate_values(fields, &raw) {
            Ok(v) => v,
            Err(reason) => {
                self.production.change(|video| video.waiting = Some(Waiting::Start));
                self.say(reason);
                return Ok(());
            }
        };
        let (video_id, project) = self.production.read(|v| (v.id.clone(), v.project.clone()));
        let library = self.desk.library.clone();
        let checked_clone = checked.clone();
        let fields_clone = fields.to_vec();
        let media_check = busy(move |_| {
            let scope = VideoRef { id: &video_id, project: project.as_deref() };
            validate_resolved_media(&library, scope, &fields_clone, &checked_clone)
        })
        .await;
        if let Err(err) = media_check {
            self.production.change(|video| video.waiting = Some(Waiting::Start));
            self.say(err.to_string());
            return Ok(());
        }

        let frame_code = checked.get("frame").and_then(Value::as_str).unwrap_or("9x16").to_owned();
        let length = checked.get("length").and_then(Value::as_f64).unwrap_or(35.0);
        let year = checked.get("year").and_then(Value::as_str).unwrap_or("2026").trim().to_owned();
        write_json(&self.production.folder().join(VALUES_FILE), &Value::Object(checked))?;
        let seed = deterministic_seed(self.production.id());
        self.production.change(|video| {
            video.fill_in_skill = Some("rewind".into());
            video.name = if year.to_lowercase().contains("rewind") { year } else { format!("Rewind {year}") };
            video.aspect = Some(frame_code);
            video.duration = length;
            video.silent = true;
            video.by_hand = true;
            video.tools_chosen = true;
            video.steps = Steps::new([StepName::Export]);
            video.score = Some(Score { seed, mood: Some("warm".into()), ..Score::default() });
        });
        self.build_fill_in().await?;
        self.say("Rewind is ready to preview and export.".to_owned());
        Ok(())
    }

    /// Prepares media, runs person cut-out, mixes music, and writes `web/index.html` from `values.json`.
    pub(super) async fn build_fill_in(&self) -> Result<()> {
        let video = self.video();
        let Some(slug) = video.fill_in_skill.clone() else {
            return Err(Error::Refused("This video is not a fill-in skill"));
        };
        let folder = self.production.folder();
        let web = self.production.web();
        let values: Map<String, Value> =
            serde_json::from_slice(&fs::read(folder.join(VALUES_FILE))?).map_err(io::Error::other)?;
        if slug == "rewind" {
            return self.build_rewind(values).await;
        }
        let desk = self.desk.clone();
        let frame = video.frame();
        let duration = values.get("length").and_then(Value::as_f64).unwrap_or(video.duration.max(10.0));
        let title = values.get("title").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
        let music_code =
            values.get("music").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);

        self.production.step("Preparing photos and clips");
        let video_id = video.id.clone();
        let project = video.project.clone();
        let values_for_prep = values.clone();
        let desk_prep = desk.clone();
        let web_prep = web.clone();
        let (prepared_tiles, main_sel, page_template) = busy(move |stop| {
            let page_path = desk_prep
                .library
                .built_in_page(&slug)
                .ok_or(Error::Refused("That skill cannot be filled in directly"))?;
            let page_template = fs::read_to_string(page_path)?;
            fs::create_dir_all(web_prep.join("clips"))?;
            copy_folder(&desk_prep.places.assets.join("page"), &web_prep.join("kit"), &|_| true)?;
            desk_prep.library.scan_folders()?;
            let scope = VideoRef { id: &video_id, project: project.as_deref() };
            let tiles_raw = resolve_tile_footage(&desk_prep.library, scope, values_for_prep.get("tiles"))?;
            if tiles_raw.is_empty() {
                return Err(Error::Step("Add at least 6 photos or clips".into()));
            }
            forget_page(&web_prep)?;
            let prepared_tiles = prepare_tile_media(&desk_prep.library, &tiles_raw, &web_prep, stop)?;
            if prepared_tiles.len() < 6 {
                return Err(Error::Step("At least 6 usable photos or clips are needed".into()));
            }
            let main_sel = resolve_main_clip(&desk_prep.library, scope, values_for_prep.get("main_clip"))?;
            Ok((prepared_tiles, main_sel, page_template))
        })
        .await?;

        let mut all_clips: Vec<Clip> = prepared_tiles.iter().map(|t| t.clip.clone()).collect();
        let mut main_json = Value::Null;
        let mut mask_json = Value::Null;
        let mut cutout_json = Value::Null;

        if let Some(main) = main_sel {
            self.production.step("Preparing main clip");
            let web_main = web.clone();
            let main_kind = main.footage.kind;
            let main_clip = busy(move |stop| prepare_main_clip(&main, frame, duration, &web_main, stop)).await?;
            all_clips.push(main_clip.clone());

            if main_kind == FootageKind::Video {
                let main_mp4 = web.join("clips/main.mp4");
                let main_frames = (duration * f64::from(FPS)).round().max(1.0) as u32;
                main_json = json!({
                    "kind": "video",
                    "src": "clips/main.mp4",
                    "poster": "clips/main-poster.jpg",
                    "frames_dir": "clips/main",
                    "frames": main_frames,
                    "seconds": duration
                });
                self.production.step("Cutting out the person");
                let desk_cut = desk.clone();
                let mask_mp4 = web.join("clips/mask.mp4");
                let cutout: Cutout = busy(move |stop| {
                    let finder = desk_cut.camera.speaker_finder(stop)?;
                    let options = CutoutOptions { fps: FPS, longest: 720, accurate: false, finder, range: None };
                    Ok(cut_out(&main_mp4, &mask_mp4, &options, stop)?)
                })
                .await?;
                if cutout.has_person {
                    all_clips.push(Clip {
                        clip: "mask".into(),
                        kind: FootageKind::Video,
                        id: "mask".into(),
                        name: "mask.mp4".into(),
                        seconds: Some(duration),
                        width: Some(cutout.width),
                        height: Some(cutout.height),
                        ..Clip::default()
                    });
                    mask_json = json!({
                        "src": "clips/mask.mp4",
                        "frames_dir": "clips/mask",
                        "frames": cutout.frames.max(1)
                    });
                }
                cutout_json = json_of(cutout);
            } else {
                main_json = json!({
                    "kind": "image",
                    "src": "clips/main.jpg"
                });
            }
        }

        self.production.step("Mixing music");
        let folder_music = folder.clone();
        let desk_music = desk.clone();
        let seed = deterministic_seed(&video.id);
        let picked_song = music_code.clone();
        busy(move |stop| prepare_music(&desk_music, &folder_music, duration, seed, picked_song.as_deref(), stop))
            .await?;

        self.production.step("Building the page");
        let items_json: Vec<Value> = prepared_tiles
            .iter()
            .map(|t| {
                if t.kind == FootageKind::Video {
                    json!({
                        "kind": "video",
                        "src": t.src,
                        "frames_dir": t.frames_dir,
                        "frames": t.frames,
                        "seconds": t.seconds
                    })
                } else {
                    json!({ "kind": "image", "src": t.src })
                }
            })
            .collect();

        let fill_data = json!({
            "id": video.id,
            "width": frame.width,
            "height": frame.height,
            "fps": FPS,
            "duration": duration,
            "title": title,
            "main": main_json,
            "mask": mask_json,
            "cutout": cutout_json,
            "items": items_json
        });
        let escaped = serde_json::to_string(&fill_data).map_err(io::Error::other)?.replace("</", "<\\/");
        let inject = format!("window.__FILL__ = {escaped};");
        let html = if page_template.contains("/*__FILL_DATA__*/") {
            page_template.replacen("/*__FILL_DATA__*/", &inject, 1)
        } else {
            format!("<script>{inject}</script>\n{page_template}")
        };
        fs::write(web.join("index.html"), html)?;

        let cover_source = if web.join("clips/main-poster.jpg").is_file() {
            Some(web.join("clips/main-poster.jpg"))
        } else if web.join("clips/main.jpg").is_file() {
            Some(web.join("clips/main.jpg"))
        } else {
            prepared_tiles.first().map(|t| web.join(&t.src))
        };
        if let Some(src) = cover_source {
            let folder_cov = folder.clone();
            let _ = busy(move |stop| rewind::draw_fill_in_cover(&src, &folder_cov, frame, stop)).await;
        }

        self.production.change(|video| {
            video.duration = duration;
            video.footage = all_clips;
            video.version += 1;
            video.music = music_code.map(|code| MusicChoice { code: Some(code), ..MusicChoice::default() });
            video.scenes = vec![Scene {
                name: "Memory wall".into(),
                a: 0.0,
                b: duration,
                picture: String::new(),
                ..Scene::default()
            }];
            video.steps.reset([StepName::Export]);
        });
        Ok(())
    }

    /// Builds a Rewind fill-in video: auto-generates chapters from dates if none were provided,
    /// prepares hero-resolution media, mixes music, writes `web/index.html`, and draws `shots/cover.jpg`.
    async fn build_rewind(&self, mut values: Map<String, Value>) -> Result<()> {
        let video = self.video();
        let folder = self.production.folder();
        let web = self.production.web();
        let desk = self.desk.clone();
        let frame = video.frame();
        let duration = values.get("length").and_then(Value::as_f64).unwrap_or(video.duration.max(18.0));
        let year = values
            .get("year")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("2026")
            .to_owned();
        let music_code =
            values.get("music").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);

        self.production.step("Preparing photos and clips");
        let video_id = video.id.clone();
        let project = video.project.clone();
        let values_prep = values.clone();
        let desk_prep = desk.clone();
        let web_prep = web.clone();
        let (chapters, generated_chapters, chapters_json, all_clips, cover_source, page_template) = busy(move |stop| {
            let page_path = desk_prep
                .library
                .built_in_page("rewind")
                .ok_or(Error::Refused("That skill cannot be filled in directly"))?;
            let page_template = fs::read_to_string(page_path)?;
            fs::create_dir_all(web_prep.join("clips"))?;
            copy_folder(&desk_prep.places.assets.join("page"), &web_prep.join("kit"), &|_| true)?;
            desk_prep.library.scan_folders()?;
            let scope = VideoRef { id: &video_id, project: project.as_deref() };

            let mut generated: Option<Vec<Value>> = None;
            let chapters = match values_prep.get("chapters").and_then(Value::as_array) {
                Some(arr) if !arr.is_empty() => {
                    rewind::resolve_chapters(&desk_prep.library, scope, Some(&Value::Array(arr.clone())))?
                }
                _ => {
                    let pool = resolve_folder_footage(&desk_prep.library, scope, values_prep.get("folder"))?;
                    let auto = rewind::auto_chapters(&pool);
                    if auto.len() < 4 {
                        return Err(Error::Step("Add at least 8 photos or clips to build Rewind chapters".into()));
                    }
                    let resolved =
                        rewind::resolve_chapters(&desk_prep.library, scope, Some(&Value::Array(auto.clone())))?;
                    generated = Some(auto);
                    resolved
                }
            };
            if chapters.is_empty() {
                return Err(Error::Step("Add at least 4 chapters with 2 to 4 photos or clips each".into()));
            }
            forget_page(&web_prep)?;
            let (chapters_json, all_clips, cover_source) =
                rewind::prepare_rewind_media(&desk_prep.library, &chapters, &web_prep, stop)?;
            if chapters_json.is_empty() {
                return Err(Error::Step("Could not prepare any usable photos or clips".into()));
            }
            Ok((chapters, generated, chapters_json, all_clips, cover_source, page_template))
        })
        .await?;

        if let Some(auto) = generated_chapters {
            values.insert("chapters".into(), Value::Array(auto));
            write_json(&folder.join(VALUES_FILE), &Value::Object(values))?;
        }

        self.production.step("Mixing music");
        let folder_music = folder.clone();
        let desk_music = desk.clone();
        let seed = deterministic_seed(&video.id);
        let picked_song = music_code.clone();
        busy(move |stop| prepare_music(&desk_music, &folder_music, duration, seed, picked_song.as_deref(), stop))
            .await?;

        self.production.step("Building the page");
        let fill_data = json!({
            "id": video.id,
            "width": frame.width,
            "height": frame.height,
            "fps": FPS,
            "duration": duration,
            "year": year,
            "chapters": chapters_json
        });
        let escaped = serde_json::to_string(&fill_data).map_err(io::Error::other)?.replace("</", "<\\/");
        let inject = format!("window.__FILL__ = {escaped};");
        let html = if page_template.contains("/*__FILL_DATA__*/") {
            page_template.replacen("/*__FILL_DATA__*/", &inject, 1)
        } else {
            format!("<script>{inject}</script>\n{page_template}")
        };
        fs::write(web.join("index.html"), html)?;

        if let Some(src) = cover_source {
            let folder_cov = folder.clone();
            let _ = busy(move |stop| rewind::draw_fill_in_cover(&src, &folder_cov, frame, stop)).await;
        }

        let scenes = rewind::rewind_scenes(&chapters, duration);
        self.production.change(|video| {
            video.duration = duration;
            video.footage = all_clips;
            video.version += 1;
            video.music = music_code.map(|code| MusicChoice { code: Some(code), ..MusicChoice::default() });
            video.scenes = scenes;
            video.steps.reset([StepName::Export]);
        });
        Ok(())
    }
}

/// Deterministic 40-bit seed derived from the video id so music & layout always match for the same id.
fn deterministic_seed(id: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in id.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash & 0xff_ffff_ffff
}

/// Verifies that file/folder fields resolve to real usable files in the library.
fn validate_resolved_media(
    library: &Library,
    scope: VideoRef<'_>,
    fields: &[Field],
    values: &Map<String, Value>,
) -> Result<()> {
    for files_field in fields.iter().filter(|f| f.kind == FieldKind::Files && f.required) {
        let resolved = resolve_folder_footage(library, scope, values.get(&files_field.key))?;
        let min_items = files_field.min_items.unwrap_or(1);
        if resolved.len() < min_items {
            return Err(Error::Step(format!(
                "{} needs at least {min_items} photos or clips (found {})",
                files_field.label,
                resolved.len()
            )));
        }
    }
    if let Some(chapters_val) = values.get("chapters")
        && chapters_val.as_array().is_some_and(|a| !a.is_empty())
    {
        let _ = rewind::resolve_chapters(library, scope, Some(chapters_val))?;
    }
    if let Some(main_val) = values.get("main_clip")
        && !main_val.is_null()
        && resolve_main_clip(library, scope, Some(main_val))?.is_none()
    {
        return Err(Error::Step("The chosen main clip was not found".into()));
    }
    if let Some(music_code) = values.get("music").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
        && library.track(music_code)?.is_none()
    {
        return Err(Error::Step("The chosen song was not found".into()));
    }
    Ok(())
}

/// Resolves all photos and video clips from a linked folder and/or explicit file ids, sorted
/// chronologically by `Footage.taken` with undated files placed last in alphabetical filename order.
fn resolve_folder_footage(library: &Library, scope: VideoRef<'_>, value: Option<&Value>) -> Result<Vec<Footage>> {
    let Some(value) = value else { return Ok(Vec::new()) };
    let all = library.footage_for(scope)?;
    let folders = library.linked_folders()?;
    let mut picked: Vec<Footage> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let mut push = |item: Footage| {
        if matches!(item.kind, FootageKind::Image | FootageKind::Video) && seen.insert(item.id.clone()) {
            picked.push(item);
        }
    };

    let resolve_one = |needle: &str, all: &[Footage]| -> Option<Footage> {
        let low = needle.trim().to_lowercase();
        all.iter()
            .find(|f| f.id == needle.trim() || f.name.to_lowercase() == low || f.file.to_lowercase() == low)
            .cloned()
    };

    match value {
        Value::Array(items) => {
            for item in items {
                let key =
                    item.as_str().or_else(|| item.as_object().and_then(|m| m.get("id")?.as_str())).unwrap_or_default();
                if let Some(found) = resolve_one(key, &all) {
                    push(found);
                }
            }
        }
        Value::Object(map) => {
            if let Some(folder_key) = map.get("folder").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
            {
                let low = folder_key.to_lowercase();
                let folder_id =
                    folders.iter().find(|f| f.id == folder_key || f.name.to_lowercase() == low).map(|f| f.id.as_str());
                if let Some(fid) = folder_id {
                    for item in &all {
                        if item.folder == fid {
                            push(item.clone());
                        }
                    }
                }
            }
            if let Some(files) = map.get("files").and_then(Value::as_array) {
                for item in files {
                    let key = item
                        .as_str()
                        .or_else(|| item.as_object().and_then(|m| m.get("id")?.as_str()))
                        .unwrap_or_default();
                    if let Some(found) = resolve_one(key, &all) {
                        push(found);
                    }
                }
            }
        }
        _ => {}
    }

    rewind::sort_chronological(&mut picked);
    Ok(picked)
}

/// Resolves tile photos/videos for Memory wall, spread-sampled to `MAX_TILE_FILES`.
fn resolve_tile_footage(library: &Library, scope: VideoRef<'_>, value: Option<&Value>) -> Result<Vec<Footage>> {
    let mut picked = resolve_folder_footage(library, scope, value)?;
    if picked.len() > MAX_TILE_FILES {
        // Spread evenly across the chronological timeline so early and late memories stay represented.
        let total = picked.len();
        picked = (0..MAX_TILE_FILES).map(|i| picked[i * total / MAX_TILE_FILES].clone()).collect();
    }
    Ok(picked)
}

/// Resolves an optional main clip (`"id"` or `{"id": "...", "from": 8, "to": 20}`).
fn resolve_main_clip(library: &Library, scope: VideoRef<'_>, value: Option<&Value>) -> Result<Option<MainSelection>> {
    let Some(value) = value else { return Ok(None) };
    let (key, from, to) = match value {
        Value::Null => return Ok(None),
        Value::String(s) if s.trim().is_empty() => return Ok(None),
        Value::String(s) => (s.trim(), 0.0, None),
        Value::Object(map) => {
            let key = map.get("id").and_then(Value::as_str).map(str::trim).unwrap_or_default();
            if key.is_empty() {
                return Ok(None);
            }
            let from = map.get("from").and_then(Value::as_f64).unwrap_or(0.0).max(0.0);
            let to = map.get("to").and_then(Value::as_f64).filter(|t| *t > from);
            (key, from, to)
        }
        _ => return Ok(None),
    };
    let all = library.footage_for(scope)?;
    let low = key.to_lowercase();
    let found = all.into_iter().find(|f| {
        matches!(f.kind, FootageKind::Video | FootageKind::Image)
            && (f.id == key || f.name.to_lowercase() == low || f.file.to_lowercase() == low)
    });
    let Some(footage) = found else { return Ok(None) };
    let source = library.footage_file(&footage);
    if !source.is_file() {
        return Ok(None);
    }
    Ok(Some(MainSelection { footage, source, from, to }))
}

/// Prepares lightweight tile photos (<=480px) and tile video clips (<=360px, <=3.5s) in parallel.
fn prepare_tile_media(library: &Library, files: &[Footage], web: &Path, stop: &Stop) -> Result<Vec<PreparedTile>> {
    let clips_dir = web.join("clips");
    fs::create_dir_all(&clips_dir)?;
    let jobs: Vec<(usize, Footage, PathBuf)> =
        files.iter().enumerate().map(|(i, f)| (i, f.clone(), library.footage_file(f))).collect();

    let mut out = Vec::new();
    for chunk in jobs.chunks(3) {
        stop.check()?;
        let results: Vec<Result<Option<PreparedTile>>> = thread::scope(|scope| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|(idx, footage, source)| {
                    let clips_dir = clips_dir.as_path();
                    scope.spawn(move || prepare_one_tile(*idx, footage, source, clips_dir, stop))
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_else(|_| Err(Error::Io(io::Error::other("tile prep failed")))))
                .collect()
        });
        for item in results {
            if let Some(prepared) = item? {
                out.push(prepared);
            }
        }
    }
    Ok(out)
}

fn prepare_one_tile(
    idx: usize,
    footage: &Footage,
    source: &Path,
    clips_dir: &Path,
    stop: &Stop,
) -> Result<Option<PreparedTile>> {
    stop.check()?;
    if !source.is_file() {
        return Ok(None);
    }
    if footage.kind == FootageKind::Image {
        let name = format!("tile-p{idx:02}");
        let target = clips_dir.join(format!("{name}.jpg"));
        let scale =
            format!("scale='min({TILE_PHOTO_MAX},iw)':'min({TILE_PHOTO_MAX},ih)':force_original_aspect_ratio=decrease");
        let words = arguments![
            "-i",
            source,
            "-frames:v",
            "1",
            "-vf",
            scale,
            "-map_metadata",
            "-1",
            "-q:v",
            "4",
            "-update",
            "1",
            &target
        ];
        let ok = match Run::ffmpeg(words).patience(Duration::from_secs(60)).wait(stop) {
            Ok(_) => true,
            Err(ProgramError::Stopped) => return Err(ProgramError::Stopped.into()),
            Err(_) => {
                // HEIC fallback on macOS
                let words =
                    arguments!["-s", "format", "jpeg", "-Z", TILE_PHOTO_MAX.to_string(), source, "--out", &target];
                match Run::new("sips", words).patience(Duration::from_secs(60)).wait(stop) {
                    Ok(_) => true,
                    Err(ProgramError::Stopped) => return Err(ProgramError::Stopped.into()),
                    Err(_) => false,
                }
            }
        };
        if !ok || !target.is_file() {
            return Ok(None);
        }
        let info = probe(&target);
        let (width, height) = info.size.unzip();
        return Ok(Some(PreparedTile {
            clip: Clip {
                clip: name.clone(),
                kind: FootageKind::Image,
                id: footage.id.clone(),
                name: footage.name.clone(),
                credit: footage.credit.clone(),
                folder: footage.folder.clone(),
                width,
                height,
                ..Clip::default()
            },
            kind: FootageKind::Image,
            src: format!("clips/{name}.jpg"),
            frames_dir: None,
            frames: 1,
            seconds: 0.0,
        }));
    }

    // Small, fast-decoding video tile clip.
    let name = format!("tile-v{idx:02}");
    let target = clips_dir.join(format!("{name}.mp4"));
    let total = footage.seconds.unwrap_or(TILE_VIDEO_SECONDS).max(0.5);
    let dur = total.min(TILE_VIDEO_SECONDS);
    let start = if total > dur + 2.0 { (total - dur) * 0.25 } else { 0.0 };
    let vf = format!(
        "scale='if(gt(iw,ih),min({TILE_VIDEO_MAX},iw),-2)':'if(gt(iw,ih),-2,min({TILE_VIDEO_MAX},ih))',fps={FPS},format=yuv420p,setsar=1"
    );
    let words = arguments![
        "-ss",
        format!("{start:.3}"),
        "-t",
        format!("{dur:.3}"),
        "-i",
        source,
        "-map",
        "0:v:0",
        "-an",
        "-map_metadata",
        "-1",
        "-vf",
        vf,
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "22",
        "-g",
        "15",
        "-movflags",
        "+faststart",
        &target
    ];
    match Run::ffmpeg(words).patience(Duration::from_secs(120)).wait(stop) {
        Ok(_) => {}
        Err(ProgramError::Stopped) => return Err(ProgramError::Stopped.into()),
        Err(_) => return Ok(None),
    }
    if !fs::metadata(&target).is_ok_and(|m| m.len() >= 1000) {
        return Ok(None);
    }
    let info = probe(&target);
    let (width, height) = info.size.unzip();
    let actual = if info.seconds > 0.1 { info.seconds } else { dur };
    let frames = (actual * f64::from(FPS)).round().max(1.0) as u32;
    Ok(Some(PreparedTile {
        clip: Clip {
            clip: name.clone(),
            kind: FootageKind::Video,
            id: footage.id.clone(),
            name: footage.name.clone(),
            credit: footage.credit.clone(),
            folder: footage.folder.clone(),
            from: Some(start),
            sound: Some(false),
            seconds: Some(actual),
            width,
            height,
        },
        kind: FootageKind::Video,
        src: format!("clips/{name}.mp4"),
        frames_dir: Some(format!("clips/{name}")),
        frames,
        seconds: actual,
    }))
}

/// Cover-crops and trims the main clip to the exact target frame and duration.
fn prepare_main_clip(main: &MainSelection, frame: Frame, duration: f64, web: &Path, stop: &Stop) -> Result<Clip> {
    let clips_dir = web.join("clips");
    fs::create_dir_all(&clips_dir)?;
    let (w, h) = (frame.width, frame.height);
    let crop = format!("scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},setsar=1");

    if main.footage.kind == FootageKind::Image {
        let target = clips_dir.join("main.jpg");
        let words = arguments![
            "-i",
            &main.source,
            "-frames:v",
            "1",
            "-vf",
            crop,
            "-map_metadata",
            "-1",
            "-q:v",
            "2",
            "-update",
            "1",
            &target
        ];
        Run::ffmpeg(words).patience(Duration::from_secs(60)).wait(stop)?;
        return Ok(Clip {
            clip: "main".into(),
            kind: FootageKind::Image,
            id: main.footage.id.clone(),
            name: main.footage.name.clone(),
            credit: main.footage.credit.clone(),
            folder: main.footage.folder.clone(),
            width: Some(w),
            height: Some(h),
            ..Clip::default()
        });
    }

    let target = clips_dir.join("main.mp4");
    let source_dur = main.footage.seconds.unwrap_or(duration).max(0.5);
    let available = main.to.map_or((source_dur - main.from).max(0.5), |to| (to - main.from).max(0.5));
    let mut words = Vec::new();
    if available + 0.05 < duration {
        words.extend(arguments!["-stream_loop", "-1"]);
    }
    words.extend(arguments![
        "-ss",
        format!("{:.3}", main.from),
        "-t",
        format!("{duration:.3}"),
        "-i",
        &main.source,
        "-map",
        "0:v:0",
        "-an",
        "-map_metadata",
        "-1",
        "-vf",
        format!("{crop},fps={FPS},format=yuv420p"),
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "18",
        "-g",
        "15",
        "-movflags",
        "+faststart",
        &target
    ]);
    Run::ffmpeg(words).patience(Duration::from_secs(300)).wait(stop)?;
    let poster = clips_dir.join("main-poster.jpg");
    let _ = Run::ffmpeg(arguments!["-i", &target, "-frames:v", "1", "-q:v", "4", "-update", "1", &poster])
        .patience(Duration::from_secs(30))
        .wait(stop);
    Ok(Clip {
        clip: "main".into(),
        kind: FootageKind::Video,
        id: main.footage.id.clone(),
        name: main.footage.name.clone(),
        credit: main.footage.credit.clone(),
        folder: main.footage.folder.clone(),
        from: Some(main.from),
        sound: Some(false),
        seconds: Some(duration),
        width: Some(w),
        height: Some(h),
    })
}

/// Composes original music (default) or uses a song explicitly picked by the user.
/// Never picks one of the user's songs automatically.
fn prepare_music(
    desk: &Desk,
    folder: &Path,
    duration: f64,
    seed: u64,
    picked_song: Option<&str>,
    stop: &Stop,
) -> Result<()> {
    let build = folder.join("build");
    fs::create_dir_all(&build)?;
    // Silent voice track of exact duration so `takeworks-sound::mix` runs cleanly without narration.
    let silence = arguments![
        "-f",
        "lavfi",
        "-i",
        "anullsrc=r=48000:cl=mono",
        "-t",
        format!("{duration:.3}"),
        "-c:a",
        "pcm_s16le",
        build.join("voice.wav")
    ];
    Run::ffmpeg(silence).patience(Duration::from_secs(60)).wait(stop)?;
    write_json(&build.join("data.json"), &json!({ "duration": duration, "timeline": [{ "start": 0.0 }] }))?;

    let mut settings = Map::new();
    let mut using_user_song = false;
    if let Some(code) = picked_song
        && desk.library.use_track(code, None, folder)?.is_some()
    {
        settings.insert("track".into(), json!(true));
        using_user_song = true;
    }
    if !using_user_song {
        let score = Score { seed, mood: Some("warm".into()), ..Score::default() };
        settings.insert("score".into(), json_of(score));
    }
    write_json(&folder.join("video.json"), &Value::Object(settings))?;
    mix(&Mix { video: folder.to_owned(), sounds: desk.places.sounds() }, stop)?;
    listenable(folder, stop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_seed_matches_for_same_id() {
        assert_eq!(deterministic_seed("v-abc123"), deterministic_seed("v-abc123"));
        assert_ne!(deterministic_seed("v-abc123"), deterministic_seed("v-xyz789"));
    }
}
