//! The first versions of the app wrote Vietnamese field names, and some built-in templates had Vietnamese slugs. They
//! are translated when a file is opened.

use serde_json::{Map, Value};
use takeworks_library::todays_slug;

const VIDEO: [(&str, &str); 33] = [
    ("y", "idea"),
    ("y_hien", "idea_shown"),
    ("tieng", "language"),
    ("do3d", "use_3d"),
    ("ten", "name"),
    ("cach", "mode"),
    ("tao", "created"),
    ("dang", "current"),
    ("cho", "waiting"),
    ("sua", "editing"),
    ("loi_may", "error"),
    ("tin", "messages"),
    ("loi", "script"),
    ("mau", "templates"),
    ("mau_dau", "first_templates"),
    ("thu", "recorded"),
    ("buoc", "steps"),
    ("nguon", "sources"),
    ("doi_xuat", "export_changed"),
    ("gia", "price"),
    ("doc", "read"),
    ("ngo", "doubts"),
    ("chon", "choices"),
    ("trich", "citations"),
    ("dai", "duration"),
    ("cau", "sentences"),
    ("nghe_lai", "recheck"),
    ("phien", "session_id"),
    ("phien_may", "session_agent"),
    ("canh", "scenes"),
    ("khoa", "locked"),
    ("anh", "pictures"),
    ("khung", "aspect"),
];
const STEPS: [(&str, &str); 6] = [
    ("nguon", "sources"),
    ("loi", "script"),
    ("giong", "voice"),
    ("hinh", "visuals"),
    ("kiem", "check"),
    ("xuat", "export"),
];
const STEP: [(&str, &str); 3] = [("viec", "jobs"), ("tu", "started"), ("het", "ended")];
const STATES: [(&str, &str); 3] = [("xong", "done"), ("dang", "running"), ("dung", "stopped")];
const SENTENCE: [(&str, &str); 4] = [("cau", "sentence"), ("vi_sao", "reason"), ("can", "needs"), ("nguon", "sources")];
const SCENE: [(&str, &str); 2] = [("ten", "name"), ("anh", "picture")];

fn rename(map: &mut Map<String, Value>, names: &[(&str, &str)]) {
    *map = std::mem::take(map)
        .into_iter()
        .map(|(key, value)| {
            let new = names.iter().find(|(old, _)| *old == key).map(|(_, new)| (*new).to_owned());
            (new.unwrap_or(key), value)
        })
        .collect();
}

/// Gives an old file today's names. Any other file stays as it is.
pub(crate) fn translate(video: &mut Value) {
    translate_fields(video);
    for list in ["templates", "first_templates"] {
        for template in video.get_mut(list).and_then(Value::as_array_mut).into_iter().flatten() {
            if let Some(slug) = template.get("slug").and_then(Value::as_str).map(todays_slug) {
                template["slug"] = slug.to_owned().into();
            }
        }
    }
}

fn translate_fields(video: &mut Value) {
    let Some(map) = video.as_object_mut().filter(|map| map.contains_key("buoc")) else { return };
    rename(map, &VIDEO);
    if map.get("mode").and_then(Value::as_str) != Some("auto") {
        map.insert("mode".into(), "together".into());
    }
    if let Some(steps) = map.get_mut("steps").and_then(Value::as_object_mut) {
        rename(steps, &STEPS);
        for step in steps.values_mut().filter_map(Value::as_object_mut) {
            rename(step, &STEP);
            let state = step.get("st").and_then(Value::as_str).unwrap_or_default();
            if let Some((_, new)) = STATES.iter().find(|(old, _)| *old == state) {
                step.insert("st".into(), (*new).into());
            }
        }
    }
    for (list, names) in [("doubts", &SENTENCE[..]), ("citations", &SENTENCE), ("scenes", &SCENE), ("locked", &SCENE)] {
        let items = map.get_mut(list).and_then(Value::as_array_mut).into_iter().flatten();
        items.filter_map(Value::as_object_mut).for_each(|item| rename(item, names));
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::translate;
    use crate::{StepName, StepState, Video};

    #[test]
    fn an_old_file_opens() {
        let mut old = json!({
            "id": "v-1", "y": "Vì sao cửa sổ máy bay bo tròn?", "tieng": "vi", "cach": "cung", "tao": 1.5, "dang": null,
            "tin": [], "loi": ["Một câu."], "thu": false, "dai": 60.5, "phien_may": "claude",
            "buoc": {"nguon": {"st": "xong", "viec": [["Tìm", 1.0]], "tu": 1.0, "het": 2.0}, "hinh": {"st": "dung", "viec": []}},
            "templates": [{"slug": "cat-giay", "name": "Cắt giấy"}, {"slug": "mine"}, "odd"],
            "ngo": [{"cau": "a", "vi_sao": "b"}], "cau": [{"text": "a", "start": 0.0, "end": 1.0, "words": [0.0]}],
        });
        translate(&mut old);
        assert_eq!((&old["templates"][0]["slug"], &old["templates"][1]["slug"]), (&"paper-cut".into(), &"mine".into()));
        old["templates"].as_array_mut().unwrap().pop();
        let video: Video = serde_json::from_value(old).unwrap();
        assert_eq!((video.script.len(), video.duration, video.sentences.len()), (1, 60.5, 1));
        assert!(video.steps.is_done(StepName::Sources));
        assert_eq!(video.steps.0[&StepName::Sources].ended, Some(2.0));
        assert_eq!(video.steps.state(StepName::Visuals), StepState::Stopped);
        assert_eq!((video.doubts[0].reason.as_str(), video.session_agent.as_deref()), ("b", Some("claude")));
        assert!(video.other.is_empty(), "{:?}", video.other);
    }
}
