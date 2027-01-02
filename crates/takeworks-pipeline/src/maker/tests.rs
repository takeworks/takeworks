//! Whole videos, with small scripts in place of the agent, the camera and the recorder. ffmpeg is the real one.

use std::{fs, path::PathBuf, sync::Arc, time::Duration};

use serde_json::{Value, json};
use takeworks_programs::{Run, Stop, arguments};
use takeworks_timeline::Timeline;
use takeworks_video::{Message, Mode, Review, Sentence, StepName, Truthy, Video, Waiting};

use super::{ByHand, FillIn, Maker, NewVideo};
use crate::{
    Desk,
    testing::{add_fonts, desk, program},
};

mod at_once;
mod auto_skill;
mod follow;
mod killed;
mod late_footage;
mod script_lines;
mod skill;
mod talk;

const TITLE: &str = "Why Ice Floats";
const NARRATION: &str = "Ice is lighter than the water it came from. Its tiny parts stand further apart when they freeze. \
    So a cube always comes up to the top of the glass.";
const PAGE: &str = "<!doctype html><title>x</title><p>first page</p>";

struct Studio {
    home: tempfile::TempDir,
    desk: Arc<Desk>,
}

impl Studio {
    /// The agent looks for a rule whose words are in the prompt. Later rules come first.
    fn open() -> Self {
        let home = tempfile::tempdir().unwrap();
        let desk = desk(home.path());
        let root = home.path().display();
        let agent = format!(
            r#"[ "$1" = app-server ] && exit 1
asked=$(mktemp {root}/asked.XXXXXX)
cat > "$asked"
for rule in $(ls -r {root}/rules); do
    rule={root}/rules/$rule
    if grep -qF "$(cat "$rule/when")" "$asked"; then
        cat "$asked" >> "$rule/asked"
        web=$(echo {root}/videos/*/web)
        . "$rule/act"
        cat "$rule/answer"
        exit 0
    fi
done
echo '{{"type": "error", "message": "nobody expected this"}}'
cat "$asked" >> {root}/unexpected
exit 1"#
        );
        program(&home.path().join("bin/codex"), &agent);
        let camera = format!(
            r#"case "$1" in
inspect)
    mkdir -p "$3"
    ffmpeg -v error -y -f lavfi -i color=red:s=90x160 -frames:v 1 "$3/s-c00.jpg"
    color=red; grep -q blue "$2/index.html" && color=blue
    n=0
    for moment in $(echo "$5" | tr , ' '); do
        ffmpeg -v error -y -f lavfi -i "color=$color:s=90x160" -frames:v 1 "$3/s-m$(printf %02d $n).jpg"
        n=$((n + 1))
    done
    cp {root}/seen.json "$3/check.json" ;;
photos)
    mkdir -p "$3"
    echo taken >> {root}/photos
    n=0
    for moment in $(echo "$5" | tr , ' '); do
        color=red; [ $n = 1 ] && grep -q blue "$2/index.html" && color=blue
        ffmpeg -v error -y -f lavfi -i "color=$color:s=90x160" -frames:v 1 "$3/s-m$(printf %02d $n).jpg"
        n=$((n + 1))
    done ;;
video)
    mkdir -p "$3"
    ffmpeg -v error -y -f lavfi -i color=red:s=90x160:r=30 -t "$4" -pix_fmt yuv420p "$3/a.mp4"
    echo "file 'a.mp4'" > "$3/l.txt" ;;
layers)
    mkdir "$3"
    ls "$2/frames" > {root}/frames
    ffmpeg -v error -f lavfi -i "testsrc=s=90x160:r=30:d=$4" -c:v libx264 "$3/a.mp4"
    echo "file 'a.mp4'" > "$3/l.txt"
    echo '[{{"a": 0.5, "b": 1, "s": "Hi"}}]' > "$3/cap.json" ;;
esac"#
        );
        program(&home.path().join("tools/mac/recorder"), &camera);
        let scenes = json!([{"name": "Glass", "a": 0, "b": 4}]);
        fs::write(home.path().join("seen.json"), json!({"problems": [], "scenes": scenes}).to_string()).unwrap();
        let studio = Self { home, desk: Arc::new(desk) };
        studio.rule("decide YOURSELF which to use", &json!({"say": "I will draw it.", "calls": []}).to_string(), "");
        studio.rule("first line", &format!("{TITLE}\n{NARRATION}\n===\n{{\"reading_style\": {{}}}}"), "");
        studio.rule("Return only JSON", "{}", "");
        studio.rule("index.html", "I drew a glass.", &format!("echo '{PAGE}' > \"$web/index.html\""));
        studio
    }

    fn path(&self, name: &str) -> PathBuf {
        self.home.path().join(name)
    }

    /// From now on, a prompt with these words gets this answer, after running a line of shell.
    fn rule(&self, when: &str, answer: &str, act: &str) -> PathBuf {
        let rules = self.path("rules");
        fs::create_dir_all(&rules).unwrap();
        let rule = rules.join(format!("{:03}", fs::read_dir(&rules).unwrap().count()));
        fs::create_dir(&rule).unwrap();
        let line = json!({"type": "item.completed", "item": {"type": "agent_message", "text": answer}});
        let lines =
            [json!({"type": "thread.started", "thread_id": "session-1"}), line, json!({"type": "turn.completed"})];
        fs::write(rule.join("when"), when).unwrap();
        fs::write(rule.join("act"), act).unwrap();
        fs::write(rule.join("answer"), lines.map(|line| format!("{line}\n")).concat()).unwrap();
        rule.join("asked")
    }

    async fn new_video(&self, change: impl FnOnce(&mut NewVideo)) -> Maker {
        let idea = "A silent film: why ice floats".to_owned();
        let choices = json!({"voice": false, "find_sources_tool": false}).as_object().cloned();
        let mut new = NewVideo { idea, is_automatic: true, choices, ..NewVideo::default() };
        change(&mut new);
        self.desk.create(new).await.unwrap()
    }

    /// Waits for the work to end.
    async fn finish(&self, maker: &Maker) -> Video {
        // generous, because a busy computer is slow, and nothing waits once the work ends
        for _ in 0..6000 {
            if !maker.production.is_running() {
                let unexpected = fs::read_to_string(self.path("unexpected")).unwrap_or_default();
                assert_eq!(unexpected, "", "the agent was asked something new");
                return maker.video();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the work never ended: {:?}", maker.video().steps);
    }
}

async fn send(maker: &Maker, name: &str, input: Value) {
    maker.command(name, &input).await.unwrap();
}

fn said(video: &Video) -> &str {
    &video.messages.last().unwrap().text
}

#[tokio::test]
async fn an_idea_becomes_a_file() {
    let studio = Studio::open();
    let maker = studio.new_video(|_| ()).await;
    let video = studio.finish(&maker).await;
    assert_eq!(video.error, None);
    assert!(video.steps.is_done(StepName::Export), "{:?}", video.steps);
    assert_eq!((video.name.as_str(), video.script.len(), video.scenes[0].name.as_str()), (TITLE, 3, "Glass"));
    assert!(video.duration > 5.0 && video.mp4.is_some());
    let file = length_of(&maker.file());
    assert!((file - video.duration).abs() < 0.2, "{file} seconds instead of {}", video.duration);
    assert_eq!(said(&video), "I drew a glass.");

    // what is on the disk is all there is
    let read = studio.desk.videos.read(&video.id).unwrap();
    assert_eq!(read, video);
}

fn length_of(file: &std::path::Path) -> f64 {
    let words = ["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"];
    let output = std::process::Command::new("ffprobe").args(words).arg(file).output().unwrap();
    String::from_utf8(output.stdout).unwrap().trim().parse().unwrap()
}

#[tokio::test]
async fn together_it_waits_before_the_export() {
    let studio = Studio::open();
    let maker = studio.new_video(|new| new.is_automatic = false).await;
    let video = studio.finish(&maker).await;
    assert!(video.steps.is_done(StepName::Check) && !video.steps.has_begun(StepName::Export));
    assert!(maker.command("package", &json!({})).await.is_err(), "there is no file yet");
    send(&maker, "export", json!({})).await;
    let video = studio.finish(&maker).await;
    assert!(video.steps.is_done(StepName::Export) && !video.wants_export);
}

#[tokio::test]
async fn a_message_changes_the_pictures_and_can_be_taken_back() {
    let studio = Studio::open();
    let maker = studio.new_video(|_| ()).await;
    let first = studio.finish(&maker).await;
    let page = maker.production.web().join("index.html");

    studio.rule("The person just wrote", &json!({"edit_visuals": "make it blue"}).to_string(), "");
    let act = "echo '<p>blue page</p>' > \"$web/index.html\"";
    let asked = studio.rule("The person watched the current version", "It is blue now.", act);
    send(&maker, "message", json!({"text": "Make the glass blue"})).await;
    let video = studio.finish(&maker).await;
    assert_eq!(video.error, None);
    assert!(fs::read_to_string(asked).unwrap().contains("Make the glass blue"));
    assert!(fs::read_to_string(&page).unwrap().contains("blue page"));
    assert_eq!((video.script.clone(), video.version), (first.script, first.version + 1));

    send(&maker, "undo", json!({})).await;
    let video = studio.finish(&maker).await;
    assert!(fs::read_to_string(&page).unwrap().contains("first page"));
    assert!(video.steps.is_done(StepName::Export), "it goes on to the file");
}

#[tokio::test]
async fn a_message_can_ask_for_the_file() {
    let studio = Studio::open();
    let maker = studio.new_video(|new| new.is_automatic = false).await;
    let video = studio.finish(&maker).await;
    assert!(video.steps.is_done(StepName::Check) && !video.steps.is_done(StepName::Export));

    studio.rule("The person just wrote", &json!({"edit_visuals": "make it blue"}).to_string(), "");
    let act = "echo '<p>blue page</p>' > \"$web/index.html\"";
    let asked = studio.rule("The person watched the current version", "It is blue now.", act);
    send(&maker, "message", json!({"text": "Make the glass blue. Then export."})).await;
    let video = studio.finish(&maker).await;
    assert!(fs::read_to_string(asked).unwrap().contains("The app exports the file by itself"));
    assert!(video.steps.is_done(StepName::Export) && !video.wants_export);
}

#[tokio::test]
async fn a_question_changes_nothing() {
    let studio = Studio::open();
    let maker = studio.new_video(|_| ()).await;
    let before = studio.finish(&maker).await;
    studio.rule("The person just wrote", &json!({"answer": "It is about eight seconds long."}).to_string(), "");
    send(&maker, "message", json!({"text": "How long is it?"})).await;
    let video = studio.finish(&maker).await;
    assert_eq!(said(&video), "It is about eight seconds long.");
    assert_eq!((video.version, video.steps.is_done(StepName::Check)), (before.version, true));
}

#[tokio::test]
async fn new_words_are_recorded_and_the_pictures_follow() {
    let studio = Studio::open();
    let maker = studio.new_video(|_| ()).await;
    let first = studio.finish(&maker).await;
    let asked = studio.rule("The narration changed", "I moved the scenes.", "");
    let mut script = first.script.clone();
    script.push("That is why a lake freezes from the top, and why the fish below it live.".into());
    send(&maker, "script", json!({"script": script})).await;
    let video = studio.finish(&maker).await;
    assert_eq!((video.error.as_deref(), video.script.len(), said(&video)), (None, 4, "I moved the scenes."));
    assert!(video.duration > first.duration && !video.must_retime && !video.must_record_again);
    assert!(fs::read_to_string(asked).unwrap().contains(&format!("{:.3} seconds", video.duration)));
}

#[tokio::test]
async fn stopping_leaves_the_video_in_order() {
    let studio = Studio::open();
    studio.rule("index.html", "Too late.", "sleep 30");
    let maker = studio.new_video(|_| ()).await;
    while !maker.production.read(|video| video.current == Some(StepName::Visuals)) {
        assert!(maker.production.is_running(), "it ended early: {:?}", maker.video().error);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    send(&maker, "stop", json!({})).await;
    let video = studio.finish(&maker).await;
    assert_eq!((video.error, video.current), (None, None));
    assert!(video.steps.is_done(StepName::Voice) && !video.steps.is_done(StepName::Visuals));
}

#[tokio::test]
async fn a_failure_is_told_and_retry_goes_on() {
    let studio = Studio::open();
    studio.rule("index.html", "", "exit 1");
    let maker = studio.new_video(|_| ()).await;
    let video = studio.finish(&maker).await;
    assert!(!video.needs_user && video.error.is_some_and(|error| !error.is_empty()));
    studio.rule("index.html", "Now it works.", &format!("echo '{PAGE}' > \"$web/index.html\""));
    send(&maker, "next", json!({})).await;
    let video = studio.finish(&maker).await;
    assert!(video.error.is_none() && video.steps.is_done(StepName::Export));
}

#[tokio::test]
async fn another_program_cannot_spend_credits() {
    let studio = Studio::open();
    let maker = studio
        .new_video(|new| {
            new.outside = Some("Some editor".into());
            new.choices = json!({"find_sources_tool": false}).as_object().cloned();
        })
        .await;
    let video = studio.finish(&maker).await;
    // the free voice of an English video needs no question, but its program is not here
    assert!(video.error.is_some() && video.request.is_none());
    maker.production.change(|video| (video.english_voice, video.voice_approved) = (Some("paid".into()), false));
    send(&maker, "next", json!({})).await;
    let video = studio.finish(&maker).await;
    let request = video.request.unwrap();
    assert_eq!((video.waiting, request.kind.as_str()), (Some(Waiting::Voice), "first_voice"));
    assert!(maker.command("approve", &json!({})).await.is_err(), "only the card answers it");
    send(&maker, "request", json!({"code": request.code, "approved": false})).await;
    let video = studio.finish(&maker).await;
    assert!(video.silent && video.steps.is_done(StepName::Export), "{:?}", video.error);
}

#[tokio::test]
async fn another_frame_is_another_video() {
    let studio = Studio::open();
    let maker = studio.new_video(|_| ()).await;
    studio.finish(&maker).await;
    // the stand-in agent draws in every folder it finds
    studio.rule("index.html", "Wide now.", "for web in $web; do echo '<p>wide</p>' > \"$web/index.html\"; done");
    let wide = maker.change_frame("16x9").await.unwrap();
    assert_ne!(wide.production.id(), maker.production.id());
    let video = studio.finish(&wide).await;
    assert_eq!((video.frame().code, video.name.as_str()), ("16x9", "Why Ice Floats (16:9)"));
    assert!(video.steps.is_done(StepName::Export) && maker.change_frame("16x9").await.is_ok());
    assert_eq!(studio.desk.productions.list().len(), 2, "the second time it is found");
    assert_eq!(maker.video().mode, Mode::Auto);
}

#[tokio::test]
async fn edits_by_hand_need_no_agent() {
    let studio = Studio::open();
    let maker = studio.new_video(|_| ()).await;
    let video = studio.finish(&maker).await;
    let edit = json!({"i": "m1", "k": "text", "p": ["body", 0], "g": "P", "x": 12, "y": 0});
    send(&maker, "edits", json!({"edits": [edit]})).await;
    assert!(!maker.video().steps.is_done(StepName::Export), "the file is old now");
    let page = fs::read_to_string(maker.production.web().join("index.html")).unwrap();
    assert!(page.contains("tw-edits") && maker.video().manual_edits.len() == 1);
    assert!(maker.command("edits", &json!({"edits": [{"i": "../x"}]})).await.is_err());
    assert_eq!(maker.video().version, video.version);
    assert!(maker.command("lock", &json!({"i": 9, "enabled": true})).await.is_err());
    send(&maker, "lock", json!({"i": 0, "enabled": true})).await;
    assert_eq!(maker.video().locked[0].name, "Glass");
}

#[tokio::test]
async fn a_message_reaches_the_work_at_hand() {
    let studio = Studio::open();
    // new words mean a new plan, made from the whole request
    let calls = json!([{"tool": "no_voice", "input": {}}]);
    studio.rule("decide YOURSELF which to use", &json!({"say": "With a fish.", "calls": calls}).to_string(), "");
    let maker = studio.new_video(|new| new.is_paused = true).await;
    let message = Message { text: "And a fish".into(), at: 5.0, is_unread: Truthy(true), ..Message::default() };
    maker.production.change(|video| video.messages.push(message));
    maker.start();
    let video = studio.finish(&maker).await;
    assert_eq!(video.error, None);
    assert!(video.idea.ends_with("They added: And a fish") && video.steps.is_done(StepName::Export));
}

#[tokio::test]
async fn a_cut_video_becomes_a_package() {
    let studio = Studio::open();
    let maker = studio.new_video(|_| ()).await;
    let seconds = studio.finish(&maker).await.duration;
    let (folder, web) = (maker.production.folder(), maker.production.web());
    // a cut has its footage beside the page, and one sound instead of separate tracks
    let words = ["-v", "error", "-f", "lavfi", "-i", "testsrc=s=90x160:r=30", "-t"];
    let mut footage = std::process::Command::new("ffmpeg");
    assert!(footage.args(words).arg(seconds.to_string()).arg(web.join("footage.mp4")).status().unwrap().success());
    for track in ["voice.wav", "bed.wav", "fx.wav", "pre.wav"] {
        let _ = fs::remove_file(folder.join("build").join(track));
    }
    fs::write(folder.join("plan.json"), "{}").unwrap();
    maker.production.change(|video| video.is_cut = true);

    send(&maker, "package", json!({})).await;
    let package = loop {
        tokio::time::sleep(Duration::from_millis(20)).await;
        let package = maker.video().package.unwrap();
        if package.st != "running" {
            break package;
        }
    };
    assert_eq!((package.st.as_str(), package.jobs.as_str()), ("done", ""));
    let made = folder.join(package.folder.unwrap());
    assert!(made.join("audio/full-mix.wav").is_file() && made.join("scenes").read_dir().unwrap().count() == 1);
    // the recorder saw every frame of the footage, and none of them stays
    let frames = fs::read_to_string(studio.path("frames")).unwrap().lines().count();
    assert!(frames.abs_diff((seconds * 30.0).round() as usize) <= 1, "{frames} frames for {seconds} seconds");
    assert!(!web.join("frames").exists());
}

#[tokio::test]
async fn a_recording_moves_into_its_video() {
    let studio = Studio::open();
    let recording = studio.path("talk.wav");
    fs::write(&recording, "sound").unwrap();
    let maker = studio
        .new_video(|new| {
            (new.recording, new.is_paused, new.choices) = (Some(recording.clone()), true, None);
            new.idea = "Recording talk".into();
        })
        .await;
    let video = maker.video();
    assert!(video.recorded);
    assert!(!recording.exists(), "it moved into the folder of the video");
}

/// Real footage of six seconds, with invented words. No agent and nobody to listen is needed after the choice.
#[tokio::test]
async fn chosen_sentences_become_a_page_over_footage() {
    let studio = Studio::open();
    let maker = studio.new_video(|_| ()).await;
    studio.finish(&maker).await;
    let build = maker.production.folder().join("build");
    fs::create_dir_all(build.join("source-0")).unwrap();
    let make = |words: &str, target: &str| {
        let words = words.split(' ').chain(["-y", target]).map(str::to_owned);
        let done = std::process::Command::new("ffmpeg").args(["-v", "error"]).args(words).current_dir(&build).status();
        assert!(done.unwrap().success());
    };
    make("-f lavfi -i testsrc=s=320x180:r=25:d=6 -pix_fmt yuv420p", "source-0/source.mp4");
    let tone = "aevalsrc='0.4*sin(1256*t)*(between(t,0.5,2)+between(t,2.6,4)+between(t,4.6,5.6))':s=48000:d=6";
    make(&format!("-f lavfi -i {tone} -ac 2"), "source-0/sound.wav");
    let words = json!([
        ["Tea", 0.5, 1.0, 0],
        ["is", 1.0, 1.2, 0],
        ["hot.", 1.2, 2.0, 0],
        ["Um,", 2.6, 4.0, 0],
        ["drink", 4.6, 5.0, 0],
        ["slowly.", 5.0, 5.6, 0]
    ]);
    fs::write(build.join("words.json"), words.to_string()).unwrap();
    fs::remove_file(maker.production.web().join("footage.mp4")).ok();
    maker.production.change(|video| {
        // the shape of the footage, which needs no search for faces
        (video.is_cut, video.aspect) = (true, Some("16x9".into()));
        video.parts = vec![takeworks_video::Part { a: 100.0, b: 106.0, offset: 100.0, ..Default::default() }];
        let sentence = |from, to, words: &str| json!({"started": from, "until": to, "wording": words});
        let scenes = json!([{"name": "Tea", "subheading": "Hot tea", "number": 1, "sentence": [sentence(0, 2, "Tea is hot."), sentence(4, 5, "Drink slowly.")]}]);
        let narration = json!({"scenes": scenes, "stuck": [], "show_captions": true, "caption_size": 1});
        video.narration = serde_json::from_value(narration).unwrap();
    });
    // words are counted from the start of the original
    let shifted: Vec<takeworks_cut::Word> = serde_json::from_value(words).unwrap();
    let shifted: Vec<_> = shifted.into_iter().map(|w| takeworks_cut::Word(w.0, w.1 + 100.0, w.2 + 100.0, 0)).collect();
    fs::write(build.join("words.json"), json!(shifted).to_string()).unwrap();

    maker.record().await.unwrap();
    maker.draw_cut_page().await.unwrap();
    let video = maker.video();
    assert_eq!(video.sentences.len(), 2);
    assert!(video.duration > 2.8 && video.duration < 3.9, "{} seconds", video.duration);
    let web = maker.production.web();
    for file in [web.join("footage.mp4"), build.join("mix.wav"), maker.production.folder().join("listen.m4a")] {
        let file = length_of(&file);
        assert!((file - video.duration).abs() < 0.1, "{file} seconds instead of {}", video.duration);
    }
    let page = fs::read_to_string(web.join("index.html")).unwrap();
    assert!(page.contains("<span>Tea is hot.</span>") && page.contains("Hot tea") && !page.contains("Um,"));

    // everything skipped is said plainly
    maker.production.change(|video| video.narration.as_mut().unwrap().scenes.clear());
    assert!(maker.record().await.unwrap_err().to_string().contains("cut everything"));
}

#[tokio::test]
async fn a_video_by_hand_never_asks_an_agent() {
    let studio = Studio::open();
    let new = |aspect: &str| ByHand { title: Some(" My  trip ".into()), aspect: Some(aspect.into()), project: None };
    let maker = studio.desk.create_by_hand(new("16x9")).await.unwrap();
    let video = maker.video();
    assert_eq!((video.name.as_str(), video.frame().code, video.by_hand), ("My trip", "16x9", true));
    assert!(!maker.production.is_running());
    assert_eq!(studio.desk.videos.read(&video.id).unwrap(), video);

    // starting it, as Retry does, finds nothing to do
    maker.start();
    let video = studio.finish(&maker).await;
    assert_eq!((video.error, video.messages.len()), (None, 0));
    assert!(maker.command("export", &json!({})).await.is_err(), "it is empty");

    // with a page it exports without a check
    fs::write(maker.production.web().join("index.html"), PAGE).unwrap();
    fs::create_dir_all(maker.production.folder().join("build")).unwrap();
    let sound = maker.production.folder().join("build/mix.wav");
    let words = ["-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000", "-t", "2"];
    assert!(std::process::Command::new("ffmpeg").args(words).arg(sound).status().unwrap().success());
    maker.production.change(|video| video.duration = 2.0);
    send(&maker, "export", json!({})).await;
    let video = studio.finish(&maker).await;
    assert_eq!(video.error, None);
    assert!(video.steps.is_done(StepName::Export) && !video.steps.is_done(StepName::Check) && video.mp4.is_some());

    assert!(studio.desk.create_by_hand(new("7x3")).await.is_err());
    assert_eq!(studio.desk.create_by_hand(new("1x1")).await.unwrap().video().name, "My trip 2");
}

/// Makes a file with `ffmpeg` and puts it in Footage. The answer is its id.
fn footage(studio: &Studio, name: &str, words: &str) -> String {
    let file = studio.path(name);
    let done =
        std::process::Command::new("ffmpeg").args(["-v", "error"]).args(words.split(' ')).arg(&file).status().unwrap();
    assert!(done.success());
    studio.desk.library.add_footage(&file, name, "all", "").unwrap().id
}

async fn copied(maker: &Maker) {
    for _ in 0..1500 {
        let is_ready = |media: &takeworks_timeline::Media| media.copy != takeworks_timeline::Copy::Running;
        if maker.production.read(|video| video.timeline.known().unwrap().media.iter().all(is_ready)) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the files were never copied");
}

/// The colour in the middle of a picture of a film: red, green, blue.
fn colour(file: &std::path::Path, picture: usize) -> [u8; 3] {
    // reads them all and then picks one: ffmpeg 9.1 writes nothing when only the last picture is selected
    let filter = "crop=8:8,scale=1:1,format=rgb24";
    let words = ["-v", "error", "-i", file.to_str().unwrap(), "-vf", filter, "-fps_mode", "passthrough"];
    let film = std::process::Command::new("ffmpeg").args(words).args(["-f", "rawvideo", "-"]).output().unwrap();
    film.stdout.as_chunks::<3>().0[picture]
}

fn is_near(found: [u8; 3], expected: [u8; 3]) -> bool {
    found.iter().zip(expected).all(|(a, b)| a.abs_diff(b) < 16)
}

#[tokio::test]
async fn extra_wide_and_tall_exports_keep_the_selected_frame() {
    let studio = Studio::open();
    let clip = footage(&studio, "short.mp4", "-f lavfi -i color=red:s=640x360:r=30:d=0.5");
    let new = ByHand { aspect: Some("18x9".into()), ..ByHand::default() };
    let maker = studio.desk.create_by_hand(new).await.unwrap();
    maker.command("timeline", &json!({"do": "use", "footage": clip})).await.unwrap();
    copied(&maker).await;
    let export = async |maker: &Maker| {
        send(maker, "export", json!({})).await;
        let video = studio.finish(maker).await;
        assert_eq!(video.error, None);
        takeworks_library::probe(&maker.file()).size.unwrap()
    };
    assert_eq!(export(&maker).await, (2160, 1080));
    let tall = maker.change_frame("9x18").await.unwrap();
    assert_eq!(export(&tall).await, (1080, 2160));
}

#[tokio::test]
async fn a_video_is_made_by_hand_from_start_to_file() {
    let studio = Studio::open();
    let red = footage(&studio, "red.mp4", "-f lavfi -i color=red:s=640x360:r=25:d=2 -f lavfi -i sine=d=2 -c:a aac");
    let blue = footage(&studio, "blue.jpg", "-f lavfi -i color=blue:s=400x800 -frames:v 1");
    let beep = footage(&studio, "beep.wav", "-f lavfi -i sine=f=900:d=1");
    let new = ByHand { aspect: Some("9x16".into()), ..ByHand::default() };
    let maker = studio.desk.create_by_hand(new).await.unwrap();
    let edit = async |input: Value| maker.command("timeline", &input).await;
    assert!(maker.command("export", &json!({})).await.is_err(), "it is empty");

    edit(json!({"do": "use", "footage": red})).await.unwrap();
    edit(json!({"do": "use", "footage": blue})).await.unwrap();
    edit(json!({"do": "use", "footage": beep, "track": "music", "start": 30})).await.unwrap();
    // a clip can be cut before its copy is there
    edit(json!({"do": "edit", "commands": [{"do": "split", "id": "i2", "at": 40}]})).await.unwrap();
    copied(&maker).await;
    let video = maker.video();
    let timeline = video.timeline.known().unwrap();
    assert_eq!((timeline.frames(), video.duration), (150, 5.0));
    assert!(timeline.media.iter().all(|media| media.copy == takeworks_timeline::Copy::Ready), "{timeline:?}");
    assert_eq!((timeline.media[0].frames, timeline.media[0].width), (60, 640));
    let about: Value =
        serde_json::from_slice(&fs::read(maker.production.web().join("clips/red-1.json")).unwrap()).unwrap();
    assert_eq!((&about["tiles"], about["peaks"].as_array().unwrap().len()), (&json!(2), 50));

    // the same file twice is copied once, and every step can be taken back
    edit(json!({"do": "use", "footage": red, "index": 0})).await.unwrap();
    let ids = |maker: &Maker| maker.production.read(|video| video.timeline.known().unwrap().items.len());
    assert_eq!((ids(&maker), maker.video().timeline.known().unwrap().media.len()), (5, 3));
    edit(json!({"do": "undo"})).await.unwrap();
    assert_eq!((ids(&maker), maker.history_counts()), (4, (4, 1)));
    let stale = json!({"do": "edit", "base": 1, "commands": [{"do": "delete", "ids": ["i2"]}]});
    assert!(edit(stale).await.unwrap_err().to_string().contains("changed in the meantime"));
    edit(json!({"do": "edit", "commands": [{"do": "set", "ids": ["i4"], "fit": "fit"}]})).await.unwrap();

    send(&maker, "export", json!({})).await;
    let video = studio.finish(&maker).await;
    assert_eq!(video.error, None);
    assert!(video.steps.is_done(StepName::Export) && video.messages.is_empty());
    assert_eq!(video.mp4.as_ref().unwrap().version, video.version);
    let file = maker.file();
    assert!((length_of(&file) - 5.0).abs() < 0.05);
    assert!(is_near(colour(&file, 0), [255, 0, 0]) && is_near(colour(&file, 59), [255, 0, 0]));
    assert!(is_near(colour(&file, 60), [0, 0, 255]) && is_near(colour(&file, 149), [0, 0, 255]));

    // a change afterwards asks for a new file, and what was undone survives a restart
    edit(json!({"do": "undo"})).await.unwrap();
    assert!(!maker.is_exported());
    let again = crate::Productions::open(studio.desk.videos.clone(), crate::Events::default());
    let again = studio.desk.maker(again.get(&video.id).unwrap());
    assert_eq!(again.history_counts(), maker.history_counts());
    assert!(again.command("timeline", &json!({"do": "redo"})).await.is_ok());
    assert!(studio.path(&format!("videos/{}/shots/cover.jpg", video.id)).is_file());
}

/// Two scenes of a second each, on a page that is red. The recorder films the first one red and the second one blue.
async fn drawn_in_two_scenes(studio: &Studio) -> Maker {
    let scenes = json!([{"name": "Ice", "a": 0, "b": 1}, {"name": "Glass", "a": 1, "b": 9}]);
    fs::write(studio.path("seen.json"), json!({"problems": [], "scenes": scenes}).to_string()).unwrap();
    let recorder = studio.path("tools/mac/recorder");
    let script = fs::read_to_string(&recorder).unwrap().replace(
        "color=red:s=90x160:r=30 -t",
        "color=red:s=90x160:r=30,drawbox=t=fill:color=blue:enable='gte(t\\,1)' -t",
    );
    fs::write(&recorder, script).unwrap();
    let maker = studio.new_video(|new| new.is_automatic = false).await;
    let video = studio.finish(&maker).await;
    assert_eq!((video.error, video.scenes.len()), (None, 2));
    maker
}

fn on_main_track(maker: &Maker) -> Vec<(String, u32, u32)> {
    let video = maker.video();
    let placed = video.timeline.known().unwrap().placed();
    let main = placed.iter().filter(|part| part.item.track == takeworks_timeline::Track::Main);
    main.map(|part| (part.media.name.clone(), part.item.from, part.item.length)).collect()
}

#[tokio::test]
async fn scenes_an_agent_drew_are_cut_by_hand() {
    let studio = Studio::open();
    let maker = drawn_in_two_scenes(&studio).await;
    let build = maker.production.folder().join("build");
    let mix = fs::read(build.join("mix.wav")).unwrap();
    // nothing is kept until something is cut, but the interface can show it
    let view = maker.view();
    assert_eq!((&view["arranged"], view["timeline"]["items"].as_array().unwrap().len()), (&json!(false), 3));
    assert!(maker.video().timeline.known().is_none() && !maker.is_from_timeline());

    // it can be heard and seen before anything is cut, and that changes nothing
    send(&maker, "timeline", json!({"do": "begin"})).await;
    assert!(build.join("clip-page-sound.wav").is_file() && maker.arrangement().is_some());
    assert!(maker.production.web().join("clips/page-sound.json").is_file());
    assert!(maker.video().timeline.known().is_none());

    // without its sound it is only shown, and the interface can say why
    assert!(view.get("no_timeline").is_none());
    let (mix_file, heard) = (build.join("mix.wav"), maker.production.folder().join("listen.m4a"));
    let kept = fs::read(&heard).unwrap();
    fs::remove_file(&mix_file).unwrap();
    assert!(maker.view().get("no_timeline").is_none(), "the file the app plays is enough");
    fs::remove_file(&heard).unwrap();
    assert!(maker.view()["no_timeline"].as_str().unwrap().contains("sound"));
    fs::write(&heard, kept).unwrap();
    fs::write(&mix_file, &mix).unwrap();

    let glass = view["timeline"]["items"][1]["id"].clone();
    let ice = view["timeline"]["items"][0]["id"].clone();
    let commands =
        json!([{"do": "trim", "id": glass, "from": 0, "length": 30}, {"do": "move", "id": glass, "index": 0}]);
    send(&maker, "timeline", json!({"do": "edit", "base": view["timeline"]["revision"], "commands": commands})).await;
    // the first scene holds its last picture for a second
    let longer = json!([{"do": "trim", "id": ice, "from": 0, "length": 60}]);
    send(&maker, "timeline", json!({"do": "edit", "commands": longer})).await;
    let clip = footage(&studio, "green.mp4", "-f lavfi -i color=lime:s=90x160:r=30:d=1");
    send(&maker, "timeline", json!({"do": "use", "footage": clip, "index": 1})).await;
    copied(&maker).await;
    let cut = [("Glass", 0, 30), ("green.mp4", 0, 30), ("Ice", 0, 60)].map(|(name, a, b)| (name.to_owned(), a, b));
    assert_eq!(on_main_track(&maker), cut);
    let page = maker.video().duration;
    // the list of videos shows the cut length, and still a picture of the page
    let summary = maker.summary();
    assert_eq!(summary["duration"], json!(4.0));
    assert_eq!(summary["picture"], json!(maker.video().scenes[0].picture));

    for _ in 0..2 {
        send(&maker, "export", json!({})).await;
        let video = studio.finish(&maker).await;
        assert_eq!(video.error, None);
        assert!((length_of(&maker.file()) - 4.0).abs() < 0.05, "{}", length_of(&maker.file()));
        assert!((video.duration - page).abs() < 1e-9, "the page is as long as before");
        assert!(fs::read(build.join("mix.wav")).unwrap() == mix, "the sound of the page is still whole");
    }
    let colours = [0.5, 1.5, 2.5, 3.8].map(|second| colour(&maker.file(), (second * 30.0) as usize));
    for (seen, expected) in colours.iter().zip([[0, 0, 255], [0, 255, 0], [255, 0, 0], [255, 0, 0]]) {
        assert!(is_near(*seen, expected), "{colours:?}");
    }
    assert!(maker.command("package", &json!({})).await.is_err(), "the folder would not have the cuts");

    // back to the start: the video is the page again
    for _ in 0..3 {
        send(&maker, "timeline", json!({"do": "undo"})).await;
    }
    assert!(!maker.is_from_timeline() && maker.view()["arranged"] == json!(false));
    send(&maker, "export", json!({})).await;
    let video = studio.finish(&maker).await;
    assert!((length_of(&maker.file()) - video.duration).abs() < 0.2);
}

#[tokio::test]
async fn cuts_by_hand_stay_when_the_agent_draws_again() {
    let studio = Studio::open();
    let maker = drawn_in_two_scenes(&studio).await;
    let items = maker.view()["timeline"]["items"].clone();
    let commands = json!([{"do": "trim", "id": items[1]["id"], "from": 0, "length": 45},
        {"do": "move", "id": items[1]["id"], "index": 0}]);
    send(&maker, "timeline", json!({"do": "edit", "commands": commands})).await;

    // the agent makes the first scene longer, and shortens the second one on the timeline
    let scenes = json!([{"name": "Ice", "a": 0, "b": 2}, {"name": "Glass", "a": 2, "b": 9}]);
    let seen = json!({"problems": [], "scenes": scenes}).to_string();
    studio.rule("The person just wrote", &json!({"edit_visuals": "make it blue"}).to_string(), "");
    let base = maker.video().timeline.known().unwrap().revision;
    let shorter = json!({"base": base, "commands": [{"do": "trim", "id": items[1]["id"], "from": 0, "length": 40}]});
    let act = format!(
        "echo '<p>blue page</p>' > \"$web/index.html\"; printf '%s' '{seen}' > {}\n",
        studio.path("seen.json").display()
    ) + &runs("edit_timeline", &shorter);
    let asked = studio.rule("The person watched the current version", "The ice stays longer.", &act);
    send(&maker, "message", json!({"text": "Show the ice for longer"})).await;
    let video = studio.finish(&maker).await;
    assert_eq!(video.error, None);
    assert_eq!(on_main_track(&maker), [("Glass".to_owned(), 0, 40), ("Ice".to_owned(), 0, 60)]);
    let answers = fs::read_to_string(maker.production.web().join("answers")).unwrap();
    assert!(answers.starts_with("Done."), "{answers}");
    let asked = fs::read_to_string(asked).unwrap();
    assert!(asked.contains("THE TIMELINE") && !asked.contains("You edit the video"));
    assert_eq!(maker.history_counts(), (2, 0), "all the agent did there is one step");

    // the page goes back in one step too, and the cuts stay
    let scenes = json!([{"name": "Ice", "a": 0, "b": 1}, {"name": "Glass", "a": 1, "b": 9}]);
    fs::write(studio.path("seen.json"), json!({"problems": [], "scenes": scenes}).to_string()).unwrap();
    send(&maker, "undo", json!({})).await;
    studio.finish(&maker).await;
    assert_eq!(on_main_track(&maker), [("Glass".to_owned(), 0, 40), ("Ice".to_owned(), 0, 30)]);
}

#[tokio::test]
async fn a_change_of_a_cut_video_is_seen_next_to_what_was_and_goes_back_whole() {
    for (is_kept, changes_since) in [(true, false), (false, false), (false, true)] {
        let studio = Studio::open();
        let maker = drawn_in_two_scenes(&studio).await;
        let items = maker.view()["timeline"]["items"].clone();
        let glass_first = json!([{"do": "move", "id": items[1]["id"], "index": 0}]);
        send(&maker, "timeline", json!({"do": "edit", "commands": glass_first})).await;
        let before = on_main_track(&maker);
        let folder = maker.production.folder();
        let photo = fs::read(folder.join("shots").join(&maker.video().scenes[0].picture)).unwrap();

        // the page gets other times, and a fault that the agent has to repair in a second turn
        let scenes = json!([{"name": "Ice", "a": 0, "b": 2}, {"name": "Glass", "a": 2, "b": 9}]);
        let file = studio.path("seen.json");
        let seen = |problems: Value| {
            format!("printf '%s' '{}' > {}\n", json!({"problems": problems, "scenes": scenes}), file.display())
        };
        studio.rule("The person just wrote", &json!({"edit_visuals": "make it blue"}).to_string(), "");
        let base = maker.video().timeline.known().unwrap().revision;
        let shorter =
            json!({"base": base, "commands": [{"do": "trim", "id": items[1]["id"], "from": 0, "length": 40}]});
        let act = "echo '<p>blue page</p>' > \"$web/index.html\"\n".to_owned()
            + &seen(json!(["a line leaves the picture"]))
            + &runs("edit_timeline", &shorter);
        studio.rule("The person watched the current version", "Shorter.", &act);
        studio.rule("a line leaves the picture", "Repaired.", &seen(json!([])));
        send(&maker, "message", json!({"text": "Show the glass for less long"})).await;
        studio.finish(&maker).await;
        let after = on_main_track(&maker);
        assert_ne!(after, before);
        let kept = format!("clips/before-{}", maker.video().scenes[0].picture);
        assert!(fs::read(maker.production.web().join(kept)).unwrap() == photo, "it outlives the new photos");
        let step = maker.agent_step();
        assert_eq!(step, maker.video().timeline.known().map(|timeline| timeline.revision), "still the last step");

        // the pictures of this camera are always the same, so the review is put there by hand
        if changes_since {
            let louder = |timeline: &mut Timeline| {
                timeline.items[0].volume = 0.5;
                timeline.revision += 1;
                Ok(())
            };
            maker.change_items(louder).unwrap();
        }
        let arranged = maker.keep_arranged().unwrap();
        let review = Review { before: maker.version_count() - 2, timeline: step, arranged, ..Review::default() };
        maker.production.change(|video| video.review = Some(review));
        let build = folder.join("build");
        assert!(build.join("clip-page-sound-before.wav").is_file() && maker.arrangement_before().is_some());
        let kept = maker.video().review.unwrap().arranged.unwrap().scenes[0].picture.clone();
        assert!(maker.production.web().join("clips").join(kept).is_file());
        let undo = maker.command("timeline", &json!({"do": "undo"})).await;
        assert!(undo.is_err(), "first the user says yes or no");

        if is_kept {
            send(&maker, "accept", json!({})).await;
            assert_eq!(on_main_track(&maker), after);
        } else {
            let old = json!([{"name": "Ice", "a": 0, "b": 1}, {"name": "Glass", "a": 1, "b": 9}]);
            fs::write(studio.path("seen.json"), json!({"problems": [], "scenes": old}).to_string()).unwrap();
            send(&maker, "discard", json!({})).await;
            studio.finish(&maker).await;
            assert_eq!(on_main_track(&maker) == before, !changes_since);
            let video = maker.video();
            let said = video.messages.iter().rev().find(|message| message.text.starts_with("Edit discarded"));
            assert_eq!(said.unwrap().text.contains("as it was"), !changes_since);
        }
        assert!(!build.join("clip-page-sound-before.wav").exists() && maker.arrangement_before().is_none());
    }
}

/// How loud the voice, the music and an effect are in the video, each at its own pitch, between two seconds.
fn loudness_of_parts(file: &std::path::Path) -> [f64; 3] {
    [300, 1900, 700].map(|hertz| {
        let filter = format!("bandpass=f={hertz}:w=60,bandpass=f={hertz}:w=60,volumedetect");
        let words =
            arguments!["-v", "info", "-ss", "0.3", "-t", "0.6", "-i", file, "-vn", "-af", filter, "-f", "null", "-"];
        let said = Run::ffmpeg(words).wait(&Stop::default()).unwrap().errors;
        let level = said.split("mean_volume: ").nth(1).unwrap().split(' ').next().unwrap();
        level.parse().unwrap()
    })
}

/// A mix of three tones, in place of the one the camera of these tests makes.
fn mix_tones(build: &std::path::Path) {
    let length = "9";
    for (name, tone) in
        [("voice", "0.2*sin(2*PI*300*t)"), ("bed", "0.2*sin(2*PI*1900*t)"), ("fx", "0.1*sin(2*PI*700*t)")]
    {
        let source = format!("aevalsrc='{tone}':s=48000:d={length}");
        let words = arguments!["-f", "lavfi", "-i", source, "-c:a", "pcm_s16le", build.join(format!("{name}.wav"))];
        Run::ffmpeg(words).wait(&Stop::default()).unwrap();
    }
    let parts = ["voice", "bed", "fx"].map(|name| build.join(format!("{name}.wav")));
    let filter = "[0]asplit[v][k];[1]volume=.44[b];[b][k]sidechaincompress=threshold=.03:ratio=2.5:attack=30:release=450[m];[v][m][2]amix=inputs=3:normalize=0,aformat=channel_layouts=stereo";
    let words =
        arguments!["-i", &parts[0], "-i", &parts[1], "-i", &parts[2], "-filter_complex", filter, "-c:a", "pcm_s16le"];
    for (name, louder) in [("pre", "1"), ("mix", "1.2")] {
        let words = words.iter().map(|word| {
            if word.to_str() == Some(filter) { format!("{filter},volume={louder}").into() } else { word.clone() }
        });
        let words = words.chain(arguments![build.join(format!("{name}.wav"))]).collect::<Vec<_>>();
        Run::ffmpeg(words).wait(&Stop::default()).unwrap();
    }
}

#[tokio::test]
async fn voice_music_and_effects_are_set_each_on_its_own() {
    let studio = Studio::open();
    let maker = drawn_in_two_scenes(&studio).await;
    let folder = maker.production.folder();
    let build = folder.join("build");
    mix_tones(&build);
    let export = async || {
        send(&maker, "export", json!({})).await;
        assert_eq!(studio.finish(&maker).await.error, None);
        loudness_of_parts(&maker.file())
    };
    let level = |part: &str, change: Value| {
        let mut command = json!({"do": "page_sound", "part": part});
        command.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
        json!({"do": "edit", "commands": [command]})
    };
    // a cut, so that the sound is arranged again
    let glass = maker.view()["timeline"]["items"][1]["id"].clone();
    send(&maker, "timeline", json!({"do": "edit", "commands": [{"do": "trim", "id": glass, "from": 0, "length": 30}]}))
        .await;
    let usual = export().await;
    let peaks = |name: &str| maker.production.web().join(format!("clips/page-{name}.json"));
    assert!(["voice", "effects", "music", "sound"].iter().all(|name| peaks(name).is_file()));

    // the effects are gone, voice and music are as loud next to each other as before. The export brings every film to
    // the same loudness, so only that can be compared
    send(&maker, "timeline", level("effects", json!({"silent": true}))).await;
    let silent = export().await;
    assert!(silent[2] < usual[2] - 25.0, "{silent:?} {usual:?}");
    assert!(((silent[0] - silent[1]) - (usual[0] - usual[1])).abs() < 1.0, "{silent:?} {usual:?}");

    // half the voice is 6 dB less, and the music comes forward a little because less is said
    send(&maker, "timeline", json!({"do": "undo"})).await;
    send(&maker, "timeline", level("voice", json!({"volume": 0.5}))).await;
    let half = export().await;
    assert!(((usual[0] - usual[2]) - (half[0] - half[2]) - 6.0).abs() < 0.7, "{half:?} {usual:?}");
    assert!((half[1] - half[2]) > (usual[1] - usual[2]) + 1.0, "{half:?} {usual:?}");

    // the agent reads which parts there are
    maker.tell_timeline().await.unwrap();
    let told: Value = serde_json::from_slice(&fs::read(maker.production.web().join("timeline.json")).unwrap()).unwrap();
    let voice = json!({"voice": {"volume": 0.5, "silent": false}, "effects": {"volume": 1.0, "silent": false}});
    assert_eq!(told["sound_of_the_scenes"], voice);
}

#[tokio::test]
async fn small_pictures_follow_a_change_by_hand() {
    let studio = Studio::open();
    let maker = drawn_in_two_scenes(&studio).await;
    let pictures = || maker.video().scenes.into_iter().map(|scene| scene.picture).collect::<Vec<_>>();
    let shots = maker.production.folder().join("shots");
    let red = fs::read(shots.join("s-c00.jpg")).unwrap();
    fs::write(shots.join("s-c01.jpg"), &red).unwrap();
    assert_eq!(pictures(), ["s-c00.jpg", "s-c01.jpg"]);
    let taken = || fs::read_to_string(studio.path("photos")).unwrap_or_default().lines().count();
    let paint = |label: &str| {
        let edit = json!({"i": "m1", "p": ["B", 0], "g": "div", "label": label, "m": "#0000ff"});
        send(&maker, "edits", json!({"edits": [edit]}))
    };

    // not while somebody works on a video, and once for several changes
    paint("blue").await;
    paint("blue!").await;
    let claim = maker.production.claim();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let before = taken();
    assert!(claim.is_some() && pictures()[1] == "s-c01.jpg");
    maker.production.release_unless(|_| false);
    let is_new = || pictures()[1] != "s-c01.jpg";
    until(is_new).await;

    // only the scene that looks different got another picture, under a name nobody has seen
    let now = pictures();
    assert_eq!(now[0], "s-c00.jpg");
    assert!(now[1].starts_with("s-c01-") && shots.join(&now[1]).is_file() && !shots.join("s-c01.jpg").exists());
    assert_ne!(fs::read(shots.join(&now[1])).unwrap(), red);
    assert!(taken() > before);
    // an export still looks at everything again
    assert!(maker.production.read(|video| video.new_edits));

    // opened again, nothing is left to do
    until(|| !maker.production.is_renewing.load(std::sync::atomic::Ordering::Relaxed)).await;
    let count = taken();
    send(&maker, "timeline", json!({"do": "begin"})).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!((taken(), pictures()), (count, now));
}

async fn until(is_true: impl Fn() -> bool) {
    for _ in 0..2000 {
        if is_true() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("it never came true");
}

#[tokio::test]
async fn an_old_cut_video_gets_its_music_back_as_a_row() {
    let studio = Studio::open();
    let maker = drawn_in_two_scenes(&studio).await;
    let build = maker.production.folder().join("build");
    mix_tones(&build);
    let bed = fs::read(build.join("bed.wav")).unwrap();
    for lost in ["bed.wav", "fx.wav", "pre.wav"] {
        fs::remove_file(build.join(lost)).unwrap();
    }
    // cut while only the finished mix was known
    let has_music = || {
        let view = maker.view();
        view["timeline"]["items"].as_array().unwrap().iter().any(|item| item["track"] == "music")
    };
    let glass = maker.view()["timeline"]["items"][1]["id"].clone();
    send(&maker, "timeline", json!({"do": "edit", "commands": [{"do": "trim", "id": glass, "from": 0, "length": 30}]}))
        .await;
    assert!(!has_music() && !maker.production.web().join("clips/page-voice.json").exists());
    assert_eq!(maker.page_sounds(), ["whole"]);
    let half = json!({"do": "page_sound", "part": "whole", "volume": 0.5});
    send(&maker, "timeline", json!({"do": "edit", "commands": [half]})).await;
    assert!((maker.arrangement().unwrap().parts[0].volume - 0.5).abs() < 1e-9);

    // the music is there after all, but an effect is in the mix that nobody kept: it stays one sound
    fs::write(build.join("bed.wav"), &bed).unwrap();
    fs::remove_file(build.join("page-parts.json")).unwrap();
    send(&maker, "timeline", json!({"do": "begin"})).await;
    assert!(!has_music() && maker.page_sounds() == ["whole"]);

    // with all of them it is taken apart, and the music has its place
    mix_tones(&build);
    send(&maker, "timeline", json!({"do": "begin"})).await;
    assert!(has_music() && maker.page_sounds() == ["voice", "effects"]);
    assert_eq!(maker.video().timeline.known().unwrap().page_levels().voice.volume, 0.5);
}

/// A line of shell that runs a tool as the app's program for agents does. The answers pile up in `answers`.
fn runs(tool: &str, input: &Value) -> String {
    let wish = json!([tool, input]).to_string();
    format!(
        r#"rm -f "$web/.tw-out"; printf '%s' '{wish}' > "$web/.tw-new"; mv "$web/.tw-new" "$web/.tw-in"
while [ ! -f "$web/.tw-out" ]; do sleep 0.05; done; cat "$web/.tw-out" >> "$web/answers"
"#
    )
}

#[tokio::test]
async fn hand_and_agent_share_one_timeline() {
    let studio = Studio::open();
    let red = footage(&studio, "red.mp4", "-f lavfi -i color=red:s=64x64:r=30:d=2");
    let blue = footage(&studio, "blue.jpg", "-f lavfi -i color=blue:s=64x64 -frames:v 1");
    let maker = studio.desk.create_by_hand(ByHand::default()).await.unwrap();
    send(&maker, "timeline", json!({"do": "use", "footage": red})).await;
    copied(&maker).await;
    let base = maker.video().timeline.known().unwrap().revision;

    // two calls in one turn, one that is outdated, one tool that does not exist
    let first = json!({"base": base, "commands": [{"do": "split", "id": "i2", "at": 30},
        {"do": "use", "footage": blue, "index": 1, "length": 15}]});
    let second = json!({"base": base + 1, "commands": [{"do": "delete", "ids": ["i3"]}]});
    let act = runs("edit_timeline", &first)
        + &runs("edit_timeline", &first)
        + &runs("edit_timeline", &second)
        + &runs("export_mp4", &json!({}));
    let asked = studio.rule("THE PERSON SAYS\nPut the photo", "I put the photo in at 0:01.", &act);
    send(&maker, "message", json!({"text": "Put the photo after the first second"})).await;
    let video = studio.finish(&maker).await;
    assert_eq!((video.error.as_deref(), said(&video)), (None, "I put the photo in at 0:01."));
    let lengths: Vec<_> =
        video.timeline.known().unwrap().placed().iter().map(|p| (p.media.name.clone(), p.item.length)).collect();
    assert_eq!(lengths, [("red.mp4".to_owned(), 30), ("blue.jpg".to_owned(), 15)]);
    assert!(!video.steps.is_done(StepName::Export), "nobody asked for a file");

    let web = maker.production.web();
    let answers = fs::read_to_string(web.join("answers")).unwrap();
    assert!(answers.contains("Nothing was changed: the timeline is another one"), "{answers}");
    assert!(answers.contains("There is no tool named export_mp4"), "{answers}");
    let told: Value = serde_json::from_slice(&fs::read(web.join("timeline.json")).unwrap()).unwrap();
    assert_eq!((&told["revision"], &told["seconds"]), (&json!(base + 2), &json!(1.5)));
    assert_eq!(told["can_be_added"]["footage"].as_array().unwrap().len(), 2);
    let asked = fs::read_to_string(asked).unwrap();
    assert!(asked.contains("You edit the video") && asked.contains("run edit_timeline"), "{asked}");
    assert!(web.join("clips/red-1-look.jpg").is_file());

    // both changes are one step
    assert_eq!(maker.history_counts(), (2, 0));
    send(&maker, "timeline", json!({"do": "undo"})).await;
    assert_eq!(maker.video().timeline.known().unwrap().items.len(), 1);

    // the pictures an agent takes are those of the timeline
    copied(&maker).await;
    send(&maker, "timeline", json!({"do": "redo"})).await;
    let photos = maker.photograph_timeline(&[0.5, 1.2, 9.0]).await.unwrap();
    assert_eq!(photos.len(), 2);
    let colours = [colour(&photos[0], 0), colour(&photos[1], 0)];
    assert!(is_near(colours[0], [255, 0, 0]) && is_near(colours[1], [0, 0, 255]), "{colours:?}");
}

#[tokio::test]
async fn files_that_cannot_be_used_say_why() {
    let studio = Studio::open();
    let maker = studio.desk.create_by_hand(ByHand::default()).await.unwrap();
    let missing = maker.command("timeline", &json!({"do": "use", "footage": "f-none"})).await.unwrap_err();
    assert_eq!(missing.to_string(), "This file is no longer in Footage");
    let clip = footage(&studio, "a.mp4", "-f lavfi -i color=red:s=64x64:d=1");
    let all = studio.desk.library.footage().unwrap();
    let file = studio.desk.library.footage_file(&all[0]);
    fs::write(&file, "not a film").unwrap();
    send(&maker, "timeline", json!({"do": "use", "footage": clip})).await;
    copied(&maker).await;
    let media = maker.video().timeline.known().unwrap().media[0].clone();
    assert_eq!((media.copy, media.problem.is_empty()), (takeworks_timeline::Copy::Failed, false));
    assert!(maker.command("export", &json!({})).await.unwrap_err().to_string().contains("could not be read"));
}

fn copy_memory_wall_skill(home: &std::path::Path) {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/memory-wall");
    let dst = home.join("skills/memory-wall");
    fs::create_dir_all(&dst).unwrap();
    for file in ["SKILL.md", "fields.json", "page.html"] {
        fs::copy(src.join(file), dst.join(file)).unwrap();
    }
    let page_src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/page");
    let page_dst = home.join("assets/page");
    fs::create_dir_all(&page_dst).unwrap();
    fs::copy(page_src.join("motion.js"), page_dst.join("motion.js")).unwrap();
}

fn add_six_dated_photos(studio: &Studio) -> Vec<String> {
    // Deliberately added out of date order so we verify Footage.taken sorting.
    let names = [
        "IMG_20260910_01.jpg",
        "IMG_20260115_02.jpg",
        "IMG_20260620_03.jpg",
        "IMG_20260305_04.jpg",
        "IMG_20261128_05.jpg",
        "IMG_20260418_06.jpg",
    ];
    let mut ids = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let tmp = studio.path(&format!("pic-{i}.jpg"));
        let color = format!("0x{:02x}{:02x}{:02x}", 40 + i * 30, 80 + i * 20, 120 + i * 15);
        let ok = std::process::Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                &format!("color=c={color}:s=320x240:d=0.1"),
                "-frames:v",
                "1",
            ])
            .arg(&tmp)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let added = studio.desk.library.add_footage(&tmp, name, "all", "").unwrap();
        ids.push(added.id);
    }
    ids
}

#[tokio::test]
async fn fill_in_memory_wall_builds_without_an_agent_and_never_picks_user_music() {
    let studio = Studio::open();
    copy_memory_wall_skill(studio.home.path());
    // Remove the fake agent binary to prove no agent is ever invoked.
    let _ = fs::remove_file(studio.path("bin/codex"));
    let ids = add_six_dated_photos(&studio);

    // Add a user song to verify the app NEVER picks it automatically.
    let song_src = studio.path("song.wav");
    assert!(
        std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=3"])
            .arg(&song_src)
            .status()
            .unwrap()
            .success()
    );
    let _ = studio.desk.library.add_track(
        &song_src,
        takeworks_library::Track {
            code: "user-song".into(),
            name: "My Song".into(),
            duration: 3.0,
            bpm: 120.0,
            drop_at: 1.0,
            ..takeworks_library::Track::default()
        },
    );

    // Invalid inputs are refused with a plain reason.
    let too_short = json!({ "tiles": ids, "length": 4, "frame": "9x16" }).as_object().unwrap().clone();
    assert!(
        studio
            .desk
            .create_fill_in(FillIn { skill: "memory-wall".into(), values: too_short, project: None, title: None })
            .await
            .unwrap_err()
            .to_string()
            .contains("at least 10")
    );
    let too_few = json!({ "tiles": &ids[..3], "length": 10, "frame": "9x16" }).as_object().unwrap().clone();
    assert!(
        studio
            .desk
            .create_fill_in(FillIn { skill: "memory-wall".into(), values: too_few, project: None, title: None })
            .await
            .unwrap_err()
            .to_string()
            .contains("at least 6")
    );

    // Valid photos-only wall builds with composed music and sorted tiles.
    let values = json!({
        "tiles": ids,
        "title": "2026",
        "frame": "9x16",
        "length": 10,
        "custom_extra": "kept"
    })
    .as_object()
    .unwrap()
    .clone();
    let maker = studio
        .desk
        .create_fill_in(FillIn { skill: "memory-wall".into(), values, project: None, title: None })
        .await
        .unwrap();
    let video = studio.finish(&maker).await;
    assert_eq!(video.error, None);
    assert!(video.by_hand);
    assert_eq!(video.fill_in_skill.as_deref(), Some("memory-wall"));
    assert_eq!(video.duration, 10.0);
    assert!(maker.production.web().join("index.html").is_file());
    assert!(maker.production.folder().join("build/mix.wav").is_file());
    assert!(maker.production.folder().join("listen.m4a").is_file());

    // Unknown keys survive in values.json.
    let saved_vals = maker.fill_in_values().unwrap().unwrap();
    assert_eq!(saved_vals["custom_extra"], "kept");

    // User song was NOT picked automatically; composed score was used instead.
    let vjson: Value =
        serde_json::from_slice(&fs::read(maker.production.folder().join("video.json")).unwrap()).unwrap();
    assert!(vjson.get("track").is_none(), "must never pick a user song automatically");
    assert!(vjson.get("score").is_some(), "should compose music automatically");

    // Prepared tile clips are ordered by Footage.taken (Jan -> Mar -> Apr -> Jun -> Sep -> Nov).
    let names: Vec<&str> = video.footage.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "IMG_20260115_02.jpg",
            "IMG_20260305_04.jpg",
            "IMG_20260418_06.jpg",
            "IMG_20260620_03.jpg",
            "IMG_20260910_01.jpg",
            "IMG_20261128_05.jpg",
        ]
    );

    // Updating values rebuilds into landscape 16x9.
    let updated =
        json!({ "tiles": ids, "title": "Summer", "frame": "16x9", "length": 11 }).as_object().unwrap().clone();
    maker.update_fill_in(updated).await.unwrap();
    let video = studio.finish(&maker).await;
    assert_eq!(video.error, None);
    assert_eq!(video.frame().code, "16x9");
    let html = fs::read_to_string(maker.production.web().join("index.html")).unwrap();
    assert!(html.contains("\"Summer\"") && html.contains("\"width\":1920"));

    // Export works cleanly without a Check step.
    send(&maker, "export", json!({})).await;
    let video = studio.finish(&maker).await;
    assert_eq!(video.error, None);
    assert!(video.steps.is_done(StepName::Export) && video.mp4.is_some());
}

#[tokio::test]
async fn memory_wall_tag_in_chat_leads_to_the_same_fill_in_page() {
    let studio = Studio::open();
    copy_memory_wall_skill(studio.home.path());
    let ids = add_six_dated_photos(&studio);
    let reply = json!({
        "values": {
            "tiles": ids,
            "title": "Chat 2026",
            "frame": "9x16",
            "length": 10
        }
    });
    studio.rule("filling JSON inputs for the built-in skill", &reply.to_string(), "");
    let maker = studio
        .desk
        .create(NewVideo { idea: "#Memory wall make a recap of 2026".into(), ..NewVideo::default() })
        .await
        .unwrap();
    let video = studio.finish(&maker).await;
    assert_eq!(video.error, None);
    assert_eq!(video.fill_in_skill.as_deref(), Some("memory-wall"));
    let html = fs::read_to_string(maker.production.web().join("index.html")).unwrap();
    assert!(html.contains("window.__FILL__") && html.contains("\"Chat 2026\""));

    // the same skill on a video that was told and drawn before it had fields
    assert_eq!(maker.fill_in_skill_from_templates().unwrap().as_deref(), Some("memory-wall"));
    maker.production.change(|video| {
        video.fill_in_skill = None;
        video.script = vec!["It was a good year.".into()];
    });
    assert_eq!(maker.fill_in_skill_from_templates().unwrap(), None);
}

/// Waits for captions that are being made. The answer is what went wrong, or nothing.
async fn captioned(maker: &Maker) -> String {
    for _ in 0..1500 {
        let state = maker.view()["captioning"]["state"].clone();
        if state["running"] == json!(false) {
            return state["problem"].as_str().unwrap().to_owned();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the captions were never made");
}

fn caption_lines(maker: &Maker) -> Vec<(String, u32, u32)> {
    let video = maker.video();
    let lines = video.timeline.known().unwrap().captions();
    lines.iter().map(|line| (line.text().to_owned(), line.start, line.end)).collect()
}

#[tokio::test]
async fn captions_come_from_what_is_said_and_follow_the_cuts() {
    let studio = Studio::open();
    add_fonts(studio.home.path());
    let clip = footage(
        &studio,
        "talk.mp4",
        "-f lavfi -i color=gray:s=360x640:r=30:d=4 -f lavfi -i sine=d=4 -c:v libx264 -c:a aac -shortest",
    );
    let maker = studio.desk.create_by_hand(ByHand::default()).await.unwrap();
    send(&maker, "timeline", json!({"do": "use", "footage": clip})).await;
    copied(&maker).await;

    // without the model it says so, and changes nothing
    send(&maker, "timeline", json!({"do": "make_captions"})).await;
    assert!(captioned(&maker).await.contains("model"));
    assert_eq!(maker.view()["captioning"]["missing"], json!(1));

    // what was heard once is kept, so nothing has to listen here
    fs::create_dir_all(studio.path("voices")).unwrap();
    fs::write(studio.path("voices/ggml-large-v3-turbo.bin"), "").unwrap();
    let media = maker.video().timeline.known().unwrap().media[0].clone();
    let words = json!([["Ice", 0, 10], ["floats.", 10, 28], ["Nobody", 60, 72], ["knows", 72, 84], ["why.", 84, 100]]);
    let heard = json!({"from": 0, "to": media.frames, "words": words}).to_string();
    fs::write(maker.production.folder().join(format!("build/heard-{}.json", media.clip)), heard).unwrap();
    send(&maker, "timeline", json!({"do": "make_captions", "look": "spoken"})).await;
    assert_eq!(captioned(&maker).await, "");
    assert_eq!(caption_lines(&maker), [("Ice floats.".into(), 0, 40), ("Nobody knows why.".into(), 60, 112)]);
    assert_eq!(maker.history_counts(), (2, 0), "all of them are one step");
    let view = maker.view();
    assert_eq!(
        (&view["captioning"]["missing"], view["captions"][1]["shown"].as_array().unwrap().len()),
        (&json!(0), 3)
    );

    // the first second goes, and an agent asks for another look
    let id = maker.video().timeline.known().unwrap().placed()[0].item.id.clone();
    let cut = json!([{"do": "trim", "id": id, "from": 45, "length": 75}]);
    send(&maker, "timeline", json!({"do": "edit", "commands": cut})).await;
    assert_eq!(caption_lines(&maker), [("Nobody knows why.".into(), 15, 67)]);
    let base = maker.video().timeline.known().unwrap().revision;
    let act = runs(
        "edit_timeline",
        &json!({"base": base, "commands": [{"do": "make_captions", "look": "single", "again": true}]}),
    );
    studio.rule("THE PERSON SAYS\nOne word", "Done.", &act);
    send(&maker, "message", json!({"text": "One word at a time"})).await;
    let video = studio.finish(&maker).await;
    assert_eq!(video.error, None);
    let web = maker.production.web();
    let answers = fs::read_to_string(web.join("answers")).unwrap();
    assert!(answers.contains("2 captions") || answers.contains("1 captions"), "{answers}");
    let shown = maker.view()["captions"][0]["shown"].clone();
    let shown: Vec<&str> = shown.as_array().unwrap().iter().map(|step| step[2].as_str().unwrap()).collect();
    assert_eq!(shown, ["Nobody", "knows", "why"]);
}

#[tokio::test]
async fn scenes_without_captions_of_their_own_get_the_words_they_say() {
    let studio = Studio::open();
    add_fonts(studio.home.path());
    let maker = drawn_in_two_scenes(&studio).await;
    maker.production.change(|video| {
        let say = |text: &str, start, end| Sentence { text: text.into(), start, end, ..Sentence::default() };
        video.sentences = vec![say("Ice is light.", 0.0, 0.9), say("It comes up.", 1.0, 1.9)];
    });
    // no model is needed: what is said there is known
    send(&maker, "timeline", json!({"do": "make_captions"})).await;
    assert_eq!(captioned(&maker).await, "");
    let texts = |maker: &Maker| caption_lines(maker).into_iter().map(|line| line.0).collect::<Vec<_>>();
    assert_eq!(texts(&maker), ["Ice is light.", "It comes up."]);

    // the agent lets the first scene say something else
    maker.production.change(|video| video.sentences[0].text = "Ice floats.".into());
    maker.follow_script().unwrap();
    assert_eq!(texts(&maker), ["Ice floats.", "It comes up."]);

    // a page that shows its own needs no others
    let page = r#"<div class="clip cap" data-start="0" data-duration="2">Ice floats.</div>"#;
    fs::write(maker.production.web().join("index.html"), page).unwrap();
    send(&maker, "timeline", json!({"do": "make_captions", "again": true})).await;
    assert!(captioned(&maker).await.contains("captions of their own"));
}

#[tokio::test]
async fn the_timeline_and_a_frame_are_there_right_after_drawing() {
    let studio = Studio::open();
    let maker = studio.new_video(|_| ()).await;
    studio.finish(&maker).await;
    // before drawing there is no timeline, and the error names what to do
    let fresh = studio.new_video(|new| new.is_paused = true).await;
    assert!(fresh.studio_timeline().await.unwrap().is_none());
    assert!(fresh.no_timeline_reason().contains("build_visuals"), "{}", fresh.no_timeline_reason());
    let error = fresh.studio_frame(15).await.unwrap_err().to_string();
    assert!(error.contains("build_visuals"), "{error}");
    // the photos taken while drawing already hold the scenes of the page, before the check step runs
    let folder = maker.production.folder();
    let shots = folder.join("shots");
    fs::create_dir_all(&shots).unwrap();
    let seen = json!({"problems": [], "scenes": [{"name": "Glass", "a": 0, "b": 4}]});
    fs::write(shots.join("check.json"), seen.to_string()).unwrap();
    maker.production.change(|video| {
        video.scenes.clear();
        super::reset(video, &[StepName::Check, StepName::Export]);
    });
    assert!(!maker.video().steps.is_done(StepName::Check));
    maker.note_scenes();
    assert_eq!(maker.video().scenes.len(), 1);
    let timeline = maker.studio_timeline().await.unwrap().expect("the timeline is there right after drawing");
    assert!(timeline["items"].as_array().is_some_and(|items| !items.is_empty()));
    let frame = maker.studio_frame(15).await.unwrap();
    assert!(frame.starts_with(&[0xff, 0xd8]), "a frame can be photographed without the check step");
}

#[tokio::test]
async fn studio_mcp_reads_edits_and_previews_frames() {
    let studio = Studio::open();
    let red = footage(&studio, "red.mp4", "-f lavfi -i color=red:s=64x64:r=30:d=2");
    let maker = studio.desk.create_by_hand(ByHand::default()).await.unwrap();
    send(&maker, "timeline", json!({"do":"use","footage":red})).await;
    copied(&maker).await;
    let before = maker.studio_timeline().await.unwrap().unwrap();
    let edit = json!({"base":before["revision"],"commands":[{"do":"split","id":"i2","at":30}]});
    assert!(maker.studio_edit(&edit).await.unwrap().starts_with("Done"));
    assert!(maker.studio_edit(&edit).await.unwrap().contains("Nothing was changed"));
    assert_eq!(maker.studio_timeline().await.unwrap().unwrap()["items"].as_array().unwrap().len(), 2);
    assert!(maker.studio_frame(30).await.unwrap().starts_with(&[0xff, 0xd8]));
    assert!(maker.studio_frame(60).await.is_err());
    for (command, count) in [("undo", 1), ("redo", 2)] {
        send(&maker, "timeline", json!({"do":command})).await;
        assert_eq!(maker.video().timeline.known().unwrap().items.len(), count);
    }
}
