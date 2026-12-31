use super::*;

const HEART: &str = "One small stone floats.";

const PAGE: &str = r##"<!doctype html><html><head><script src="khung/gsap.min.js"></script>
<style>@font-face{font-family:TWC;src:url(khung/tw-BeVietnamPro-Bold.ttf)}#hop{left:0}#phim>*{top:0}.toi,.ghi.x{opacity:.8}.cap .cau{color:red}.cap .tu.on{x:y}.tuoi{z:1}</style></head>
<body><div id="hop"><div id="phim"><canvas id="cv"></canvas></div><div class="toi"></div></div>
<div class="clip ghi" data-start="0">ghi phim.mp4, khung/ và anh/ là chữ</div><b class="tuoi ten">anh</b>
<div class="clip cap"><span class=cau data-cao="90">xin chào</span></div><img src="./anh/hoa.jpg"><p id="bang" class="khung">x</p>
<script>const Goc=(()=>{const v=1;const toi=t=>t;if(!window.__xuat)v.src='phim.mp4'
return{toi}})()
const l="anh",m='khung',o=q.dong;tl.to("#hop",{x:1});tl.to('.clip .dong',{});k.className='tu';x.innerHTML='<i class="so">1</i>';Goc.toi(tl.time());fetch("khung-hinh/a.jpg")</script>
<!--tw-chinh--><script type="application/json" id="tw-chinh">[{"p":["#hop"],"g":"div","l":"clip ghi","d":"ghi"}]</script><script>window.__cho=1</script><!--/tw-chinh-->
<script type="application/json" id="tieng-dong">[{"file":"khung/pop.wav"}]</script></body></html>"##;

/// Every file an older version could leave, each with its old path as its content.
fn old_video(folder: &Path) {
    let mut files: Vec<String> = FILES
        .iter()
        .filter(|(old, _)| old.contains('.') && !old.ends_with('*'))
        .map(|(old, _)| (*old).to_owned())
        .collect();
    let more = [
        "ban-thu.mov",
        "soi/scene-0.jpg",
        "nhat-ky/draw.log",
        "ban/v1.html",
        "web/khung/pop.wav",
        "web/khung/gsap.min.js",
        "web/khung/tranh/anh/a.jpg",
        "web/khung/tranh/nen/b.jpg",
        "web/khung-hinh/a.jpg",
        "web/anh/hoa.jpg",
        "web/xem-1.jpg",
        "web/xem-cu-2.jpg",
        "web/xem-tai-lieu-3.jpg",
        "web/phong-cach-1.html",
        "build/goc-0/goc.mp4",
        "build/goc-0/goc.m4a",
        "build/goc-0/tieng.wav",
        "build/goc-0/nghe.wav",
        "build/goc-0/nghe.json",
        "giong-truoc/1/ban/v1.html",
        "giong-truoc/1/ban-moi/v2.html",
        "giong-truoc/1/web/loi-doc.json",
        "giong-truoc/1/build/tieng-dong.json",
        "giong-truoc/1/nghe.m4a",
        "giong-truoc/1/ban-thu.mov",
        "dung-tiep-1/clip.mov",
    ];
    files.extend(more.map(str::to_owned));
    for file in files {
        let place = folder.join(&file);
        fs::create_dir_all(place.parent().unwrap()).unwrap();
        let is_json = file.ends_with(".json");
        fs::write(place, if is_json { format!("{{\"made\": \"{file} \"}}") } else { file }).unwrap();
    }
    fs::write(folder.join("web/index.html"), PAGE).unwrap();
    fs::write(folder.join("giong-truoc/1/web/index.html"), PAGE).unwrap();
    fs::write(folder.join("web/tieng-dong.md"), "Put them in khung/pop.wav, block `tieng-dong`.").unwrap();
    let (old, _) = recording();
    fs::create_dir_all(folder.join("voice")).unwrap();
    fs::create_dir_all(folder.join("build/voice")).unwrap();
    fs::write(
        folder.join("voice/takes.json"),
        format!(r#"{{"{old}": {{"text": "{HEART}", "seconds": 1.50}}, "abcdefabcdef": {{"text": "Đá"}}}}"#),
    )
    .unwrap();
    fs::write(folder.join(format!("voice/{old}.wav")), "take").unwrap();
    fs::write(folder.join(format!("build/voice/{old}-1.16k.wav")), "try").unwrap();
    fs::write(folder.join("build/lines.json"), format!(r#"["{old}"]"#)).unwrap();
    let about = r##"{
  "id": "v-1", "name": "phim.mp4 và anh/", "english_voice": "may:af_heart", "session_id": "s", "speed": 1.10,
  "seen": ["/p/v-1/soi/scene-0.jpg?3", "anh/hoa.jpg", "anh", "ban/v1.html"],
  "manual_edits": [{"p": ["#hop"], "l": "clip ghi", "d": "ghi"}]
}"##;
    fs::write(folder.join("app.json"), about).unwrap();
}

fn recording() -> (String, String) {
    let code = |set: &str| checksum_of(format!("en|{set}:af_heart|{HEART}").as_bytes())[..12].to_owned();
    (code("may"), code("kokoro"))
}

/// Every file with its content.
fn contents(folder: &Path) -> BTreeMap<String, String> {
    fn visit(root: &Path, place: &Path, out: &mut BTreeMap<String, String>) {
        for file in fs::read_dir(place).unwrap().map(|file| file.unwrap().path()) {
            if file.is_dir() {
                visit(root, &file, out);
            } else {
                let name = file.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                out.insert(name, fs::read_to_string(&file).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    visit(folder, folder, &mut out);
    out
}

fn made() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    old_video(folder.path());
    folder
}

#[test]
fn every_old_name_gets_its_new_one() {
    let folder = made();
    let before = contents(folder.path());
    bring_video(folder.path()).unwrap();
    let after = contents(folder.path());
    assert_eq!(after.len(), before.len(), "no file is lost and none is left over");

    let pairs = [
        ("soi/soi.json", "shots/check.json"),
        ("soi/scene-0.jpg", "shots/scene-0.jpg"),
        ("nghe.m4a", "listen.m4a"),
        ("nguon.json", "sources.json"),
        ("nhat-ky/draw.log", "logs/draw.log"),
        ("phim.json", "plan.json"),
        ("nhac/nhac.json", "music/song.json"),
        ("nhac/bai.m4a", "music/song.m4a"),
        ("ban/v1.html", "versions/v1.html"),
        ("ban-thu.mov", "recording.mov"),
        ("giong-truoc/1/ban/v1.html", "older-voices/1/versions/v1.html"),
        ("giong-truoc/1/ban-moi/v2.html", "older-voices/1/newer/v2.html"),
        ("giong-truoc/1/web/loi-doc.json", "older-voices/1/web/narration.json"),
        ("giong-truoc/1/build/tieng-dong.json", "older-voices/1/build/effects.json"),
        ("giong-truoc/1/nghe.m4a", "older-voices/1/listen.m4a"),
        ("giong-truoc/1/ban-thu.mov", "older-voices/1/recording.mov"),
        ("build/goc-0/goc.mp4", "build/source-0/source.mp4"),
        ("build/goc-0/goc.m4a", "build/source-0/source.m4a"),
        ("build/goc-0/tieng.wav", "build/source-0/sound.wav"),
        ("build/goc-0/nghe.wav", "build/source-0/heard.wav"),
        ("build/goc-0/nghe.json", "build/source-0/heard.json"),
        ("build/sach.wav", "build/clean.wav"),
        ("build/nghe.wav", "build/heard.wav"),
        ("build/nghe.json", "build/heard.json"),
        ("build/nghe2.txt", "build/heard-again.txt"),
        ("build/tu.json", "build/words.json"),
        ("build/phu-de.json", "build/captions.json"),
        ("build/mieng.json", "build/pieces.json"),
        ("build/nhip.json", "build/beats.json"),
        ("build/tieng-dong.json", "build/effects.json"),
        ("web/khung/pop.wav", "web/kit/pop.wav"),
        ("web/khung/tranh/tranh.js", "web/kit/paintings/paintings.js"),
        ("web/khung/tranh/loi.js", "web/kit/paintings/narration.js"),
        ("web/khung/tranh/anh/a.jpg", "web/kit/paintings/pictures/a.jpg"),
        ("web/khung/tranh/nen/b.jpg", "web/kit/paintings/grounds/b.jpg"),
        ("web/khung/dia-cau.js", "web/kit/globe.js"),
        ("web/khung/ve-tinh.js", "web/kit/satellite.js"),
        ("web/khung/luong-dat.js", "web/kit/cutaway.js"),
        ("web/khung-hinh/a.jpg", "web/frames/a.jpg"),
        ("web/anh/hoa.jpg", "web/pictures/hoa.jpg"),
        ("web/phim.mp4", "web/footage.mp4"),
        ("web/truoc.html", "web/before.html"),
        ("web/ban-goc.html", "web/original.html"),
        ("web/loi-doc.json", "web/narration.json"),
        ("web/tranh.md", "web/paintings.md"),
        ("web/dia-cau.md", "web/globe.md"),
        ("web/bo-3d.md", "web/cutaway.md"),
        ("web/cong-cu.md", "web/tools.md"),
        ("web/tieng-dong.md", "web/effects.md"),
        ("web/xem-1.jpg", "web/see-1.jpg"),
        ("web/xem-cu-2.jpg", "web/see-old-2.jpg"),
        ("web/xem-tai-lieu-3.jpg", "web/see-document-3.jpg"),
        ("web/phong-cach-1.html", "web/style-1.html"),
        ("dung-tiep-1/clip.mov", "dung-tiep-1/clip.mov"),
    ];
    for (old, new) in pairs {
        assert!(old == new || !after.contains_key(old), "{old} is still there");
        let kind = old.rsplit_once('.').unwrap().1;
        assert!(after.contains_key(new), "{new} is missing");
        if !matches!(kind, "md" | "js") {
            assert_eq!(after[new], before[old], "{new}");
        }
    }
    assert_eq!(after["web/effects.md"], "Put them in kit/pop.wav, block `tieng-dong`.");
}

#[test]
fn a_page_says_the_new_names_and_keeps_its_words() {
    let folder = made();
    let page = folder.path().join("web/index.html");
    let time = SystemTime::now() - Duration::from_secs(90_000);
    fs::File::options().write(true).open(&page).unwrap().set_modified(time).unwrap();
    bring_video(folder.path()).unwrap();
    let expected = r##"<!doctype html><html><head><script src="kit/gsap.min.js"></script>
<style>@font-face{font-family:TWC;src:url(kit/tw-BeVietnamPro-Bold.ttf)}#tw-frame{left:0}#tw-footage>*{top:0}.tw-shade,.tw-source.x{opacity:.8}.cap .tw-words{color:red}.cap .tw-word.on{x:y}.tuoi{z:1}</style></head>
<body><div id="tw-frame"><div id="tw-footage"><canvas id="cv"></canvas></div><div class="tw-shade"></div></div>
<div class="clip tw-source" data-start="0">ghi phim.mp4, khung/ và anh/ là chữ</div><b class="tuoi tw-title">anh</b>
<div class="clip cap"><span class=tw-words data-tw-height="90">xin chào</span></div><img src="./pictures/hoa.jpg"><p id="tw-board" class="khung">x</p>
<script>const SourceFilm=(()=>{const v=1;const toi=t=>t;if(!window.__twExport)v.src='footage.mp4'
return{at:toi}})()
const l="anh",m='khung',o=q.dong;tl.to("#tw-frame",{x:1});tl.to('.clip .tw-line',{});k.className='tw-word';x.innerHTML='<i class="tw-number">1</i>';SourceFilm.at(tl.time());fetch("frames/a.jpg")</script>
<!--tw-edits--><script type="application/json" id="tw-edits">[{"p":["#tw-frame"],"g":"div","l":"clip tw-source","d":"ghi"}]</script><script>window.__twWait=1</script><!--/tw-edits-->
<script type="application/json" id="sound-effects">[{"file":"kit/pop.wav"}]</script></body></html>"##;
    assert_eq!(fs::read_to_string(&page).unwrap(), expected);
    assert_eq!(fs::read_to_string(folder.path().join("older-voices/1/web/index.html")).unwrap(), expected);
    let kept = fs::metadata(&page).unwrap().modified().unwrap();
    assert!(kept.duration_since(time).unwrap_or_default() < Duration::from_secs(2), "the date stays");
}

#[test]
fn a_page_of_somebody_else_keeps_its_classes() {
    let page = r#"<style>.ten{a:b}</style><b class="ten dong" id="bang">x</b><script>$(".ten")</script>"#;
    assert_eq!(in_page(page, &Paths::of(&Plan::default())), page);
}

#[test]
fn the_file_of_a_video_changes_only_where_it_names_something() {
    let folder = made();
    bring_video(folder.path()).unwrap();
    let about = fs::read_to_string(folder.path().join("app.json")).unwrap();
    let expected = r##"{
  "names": 1,
  "renamed": true,
  "id": "v-1", "name": "phim.mp4 và anh/", "english_voice": "kokoro:af_heart", "session_id": "s", "speed": 1.10,
  "seen": ["/p/v-1/shots/scene-0.jpg?3", "pictures/hoa.jpg", "anh", "versions/v1.html"],
  "manual_edits": [{"p": ["#tw-frame"], "l": "clip tw-source", "d": "ghi"}]
}"##;
    assert_eq!(about, expected);
}

#[test]
fn english_recordings_stay_known() {
    let folder = made();
    let (old, new) = recording();
    bring_video(folder.path()).unwrap();
    let after = contents(folder.path());
    assert_eq!(after[&format!("voice/{new}.wav")], "take");
    assert_eq!(after[&format!("build/voice/{new}-1.16k.wav")], "try");
    assert_eq!(after["build/lines.json"], format!(r#"["{new}"]"#));
    assert!(after["voice/takes.json"].starts_with(&format!(r#"{{"{new}": {{"text""#)));
    assert!(after["voice/takes.json"].contains("abcdefabcdef"), "a Vietnamese one has the name it had");
    assert!(!after.keys().any(|name| name.contains(&old)));
}

#[test]
fn stopped_anywhere_it_goes_on_to_the_same_end() {
    let whole = made();
    bring_video(whole.path()).unwrap();
    let expected = contents(whole.path());
    let mut stops = 0;
    loop {
        let folder = made();
        let mut left = stops;
        let stopped = carry_out(folder.path(), true, true, &mut || {
            left -= 1;
            if left < 0 { Err(io::Error::other("stopped")) } else { Ok(()) }
        });
        bring_video(folder.path()).unwrap();
        assert_eq!(contents(folder.path()), expected, "stopped before step {stops}");
        if stopped.is_ok() {
            break;
        }
        stops += 1;
    }
    assert!(stops > 60, "{stops}");
}

#[test]
fn stopped_twice_with_names_in_the_way() {
    let made = || {
        let folder = made();
        for file in ["web/kit/own.svg", "shots/own.jpg", "web/footage.mp4"] {
            fs::create_dir_all(folder.path().join(file).parent().unwrap()).unwrap();
            fs::write(folder.path().join(file), format!("own {file}")).unwrap();
        }
        let page = format!("{PAGE}<img src=\"kit/own.svg\"><video src=\"footage.mp4\"></video>");
        fs::write(folder.path().join("web/index.html"), page).unwrap();
        folder
    };
    let whole = made();
    bring_video(whole.path()).unwrap();
    let expected = contents(whole.path());
    assert_eq!(expected["web/kit-2/own.svg"], "own web/kit/own.svg");
    assert_eq!(expected["shots-2/own.jpg"], "own shots/own.jpg");
    assert_eq!(expected["web/footage-2.mp4"], "own web/footage.mp4");
    assert_eq!(expected["web/footage.mp4"], "web/phim.mp4");
    let page = &expected["web/index.html"];
    assert!(page.ends_with(r#"<img src="kit-2/own.svg"><video src="footage-2.mp4"></video>"#), "{page}");
    for stops in (0..70).step_by(3) {
        let folder = made();
        for (is_new, stops) in [(true, stops), (false, 2)] {
            let mut left = stops;
            let is_new = is_new || !is_ours(&folder.path().join(JOURNAL));
            let _ = carry_out(folder.path(), is_new, true, &mut || {
                left -= 1;
                if left < 0 { Err(io::Error::other("stopped")) } else { Ok(()) }
            });
        }
        bring_video(folder.path()).unwrap();
        assert_eq!(contents(folder.path()), expected, "stopped before step {stops}");
    }
}

#[test]
fn a_draft_left_by_a_stop_is_used_up() {
    let (whole, folder) = (made(), made());
    bring_video(whole.path()).unwrap();
    for file in [".names-names.json", "web/.names-index.html", ".names-app.json"] {
        fs::write(folder.path().join(file), "half").unwrap();
    }
    bring_video(folder.path()).unwrap();
    assert_eq!(contents(folder.path()), contents(whole.path()));
}

#[test]
fn a_second_start_changes_nothing() {
    let folder = made();
    bring_video(folder.path()).unwrap();
    let first = contents(folder.path());
    bring_video(folder.path()).unwrap();
    assert_eq!(contents(folder.path()), first);
}

#[test]
fn a_video_that_is_worked_on_is_left_alone() {
    let folder = made();
    let about = fs::read_to_string(folder.path().join("app.json")).unwrap();
    fs::write(folder.path().join("app.json"), about.replacen('{', r#"{"current": "draw","#, 1)).unwrap();
    let before = contents(folder.path());
    assert_eq!(bring_video(folder.path()), Err(AT_WORK));
    assert_eq!(contents(folder.path()), before);
}

#[cfg(unix)]
#[test]
fn a_video_that_cannot_be_renamed_is_held_and_the_others_go_on() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let (stuck, fine) = (root.path().join("v-a"), root.path().join("v-b"));
    old_video(&stuck);
    old_video(&fine);
    let rights = |mode| fs::set_permissions(stuck.join("build"), fs::Permissions::from_mode(mode)).unwrap();
    rights(0o500);
    if fs::write(stuck.join("build/x"), "").is_ok() {
        rights(0o700);
        return; // this user may write everywhere
    }
    let open = || crate::Productions::open(takeworks_video::Videos::new(root.path()), crate::Events::default());
    let productions = open();
    assert!(productions.get("v-a").unwrap().held().unwrap().contains("Nothing is lost"));
    assert!(productions.get("v-b").unwrap().held().is_none());
    // what the app would save now must not hide that the work is not done
    productions.get("v-a").unwrap().change(|video| video.name = "x".into());
    rights(0o700);
    let productions = open();
    assert!(productions.get("v-a").unwrap().held().is_none());
    assert_eq!(productions.get("v-a").unwrap().read(|video| video.name.clone()), "phim.mp4 và anh/");
    let mut both = [contents(&stuck), contents(&fine)];
    for files in &mut both {
        files.remove("app.json");
    }
    assert_eq!(both[0], both[1]);
}

#[test]
fn settings_voices_and_the_library_come_along() {
    let root = tempfile::tempdir().unwrap();
    let put = |file: &str, text: &str| {
        let file = root.path().join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    };
    put("config/cai-dat.json", r#"{"english_voice": "may:bf_emma", "volume": 0.50}"#);
    put("config/khoa.json", "not a real key");
    for file in [
        "anh/mo-hinh/a.onnx",
        "anh/mo-hinh/b.onnx.tai",
        "anh/may/bin/python",
        "anh/xong",
        "viet/mo-hinh/v.bin",
        "viet/xong",
        "nghe/model.bin",
    ] {
        put(&format!("voices/{file}"), file);
    }
    put("library/nhac/rain.m4a", "song");
    put("library/du-an.json", r#"{"a": {"narrator": "may:af_heart"}}"#);
    put("library/skills/mine/SKILL.md", "---\nname: Tranh\npack: tranh\n---\npack: khac\n");
    put("library/skills/mine/examples/page.html", PAGE);
    put("community/one/SKILL.md", "---\n  pack: tranh\n---\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for file in ["config/khoa.json", "config/cai-dat.json"] {
            fs::set_permissions(root.path().join(file), fs::Permissions::from_mode(0o600)).unwrap();
        }
    }
    let bring = || {
        let at = |folder: &str| root.path().join(folder);
        bring_folders(&at("library"), &at("community"), &at("config"), &at("voices"));
        contents(root.path())
    };
    let after = bring();
    assert_eq!(after.len(), 14);
    assert_eq!(after["config/settings.json"], r#"{"english_voice": "kokoro:bf_emma", "volume": 0.50}"#);
    assert_eq!(after["config/keys.json"], "not a real key");
    assert_eq!(after["voices/english/models/a.onnx"], "anh/mo-hinh/a.onnx");
    assert_eq!(after["voices/english/models/b.onnx.part"], "anh/mo-hinh/b.onnx.tai");
    assert_eq!(after["voices/english/python/bin/python"], "anh/may/bin/python");
    assert!(after.contains_key("voices/english/tested") && after.contains_key("voices/vietnamese/tested"));
    assert_eq!(after["voices/vietnamese/models/v.bin"], "viet/mo-hinh/v.bin");
    assert_eq!(after["voices/hearing/model.bin"], "nghe/model.bin");
    assert_eq!(after["library/music/rain.m4a"], "song");
    assert_eq!(after["library/projects.json"], r#"{"a": {"narrator": "kokoro:af_heart"}}"#);
    assert_eq!(after["library/skills/mine/SKILL.md"], "---\nname: Tranh\npack: paintings\n---\npack: khac\n");
    assert!(after["library/skills/mine/examples/page.html"].contains("SourceFilm.at("));
    assert_eq!(after["community/one/SKILL.md"], "---\n  pack: paintings\n---\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for file in ["config/keys.json", "config/settings.json"] {
            assert_eq!(fs::metadata(root.path().join(file)).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }
    assert_eq!(bring(), after, "a second start changes nothing");
}

#[test]
fn a_settings_file_that_is_there_already_is_not_written_over() {
    let root = tempfile::tempdir().unwrap();
    for (file, text) in
        [("cai-dat.json", "{}"), ("settings.json", "{\"new\": 1}"), ("khoa.json", "old"), ("keys.json", "new")]
    {
        fs::write(root.path().join(file), text).unwrap();
    }
    let none = root.path().join("none");
    bring_folders(&none, &none, root.path(), &none);
    let after = contents(root.path());
    assert_eq!((after["settings.json"].as_str(), after["keys.json"].as_str()), ("{\"new\": 1}", "new"));
    assert_eq!((after["cai-dat.json"].as_str(), after["khoa.json"].as_str()), ("{}", "old"));
}
