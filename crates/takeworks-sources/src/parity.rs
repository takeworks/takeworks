//! Compares with recorded answers: what the first version of TakeWorks, written in Python, answered for the same input.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use takeworks_video::Video;

use crate::{
    Imagery, Place, Site,
    article::{Article, keywords},
    asks_for_globe, citations, clip_name, fragments, globe,
    imagery::Piece,
    is_youtube, links, needs_globe, places_question, search_question,
    youtube::tests as youtube,
};

#[derive(Deserialize)]
struct Case {
    call: String,
    input: Value,
    expected: Value,
}

fn get<T: DeserializeOwned>(input: &Value, field: &str) -> T {
    serde_json::from_value(input[field].clone()).unwrap_or_else(|e| panic!("{field}: {e}"))
}

fn answer(call: &str, input: &Value) -> Value {
    let text = || get::<String>(input, "text");
    let script = || get::<Vec<String>>(input, "script");
    let cited = || (script(), get::<Vec<citations::Citation>>(input, "citations"), get::<Vec<_>>(input, "sources"));
    match call {
        "links" => json!(links(&text())),
        "is_youtube" => json!(is_youtube(&text())),
        "site" => json!(Site::of(&text()).map(Site::name)),
        "article" => {
            let article = Article::read(&get::<String>(input, "page"));
            json!({"title": article.title, "passages": article.passages})
        }
        "about" => {
            let topic = keywords(&get::<String>(input, "topic"));
            json!(Article::read(&get::<String>(input, "page")).about(&topic, get(input, "max")))
        }
        "keywords" => json!(keywords(&text()).into_iter().collect::<BTreeSet<_>>()),
        "search_question" => {
            json!(search_question(&get::<String>(input, "topic"), &get::<Vec<String>>(input, "unreadable")))
        }
        "citation_question" => {
            let (script, old, sources) = cited();
            json!(citations::question(&script, &old, &sources))
        }
        "read_citations" => {
            let (script, old, sources) = cited();
            json!(citations::read(&script, &old, &sources, &input["answer"]))
        }
        "asks_for_globe" => json!(asks_for_globe(&text())),
        "needs_globe" => {
            let video: Video = get(input, "video");
            json!(needs_globe(&video, get(input, "asked"), get(input, "about_place"), get(input, "is_painted")))
        }
        "places_question" => json!(places_question(&script())),
        "levels" => json!(get::<Place>(input, "place").levels()),
        "piece" => {
            let piece = Piece::around(&get(input, "place"), get(input, "zoom"), get(input, "tiles"));
            json!({"address": piece.address(), "entry": piece.entry()})
        }
        "notes" => json!(globe::notes(&get::<Vec<Place>>(input, "places"), get(input, "across"))),
        "distance" => json!(globe::distance(get(input, "a"), get(input, "b"))),
        "globe_script" => {
            let toolkit = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/kits/globe");
            let imagery = Imagery::new("/nowhere", toolkit);
            let script = imagery.pack(&get::<String>(input, "name")).unwrap().script().unwrap();
            json!(format!("{:x}", Sha256::digest(script)))
        }
        "clip_name" => json!(clip_name(&get::<String>(input, "title"), get(input, "from"), get(input, "to"))),
        "index" => fragments::index(&get::<Vec<u8>>(input, "head")).map_or(Value::Null, |(fragments, start)| {
            let fragments: Vec<_> = fragments.iter().map(|f| (f.first, f.last, f.from, f.to)).collect();
            json!({"fragments": fragments, "start": start})
        }),
        "captions" => youtube::captions(&input["details"], &input["track"]),
        "streams" => youtube::streams(input),
        _ => panic!("no such function"),
    }
}

/// Numbers may differ in the last digits, and `15` equals `15.0`.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            (a - b).abs() <= 1e-9 * a.abs().max(1.0)
        }
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(key, a)| b.get(key).is_some_and(|b| same(a, b)))
        }
        _ => a == b,
    }
}

#[test]
fn answers_like_the_python_code() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("../tests/fixtures/cases.json")).unwrap();
    let mut failed: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (i, Case { call, input, expected }) in cases.iter().enumerate() {
        let ours = answer(call, input);
        if !same(&ours, expected) {
            let mut input = input.to_string();
            input.truncate(input.floor_char_boundary(300));
            failed.entry(call).or_default().push(format!("case {i} {input}\n  rust:   {ours}\n  python: {expected}"));
        }
    }
    let report: Vec<String> =
        failed.iter().map(|(call, all)| format!("{call}: {} failed, first {}", all.len(), all[0])).collect();
    assert!(report.is_empty(), "{} cases\n{}", cases.len(), report.join("\n"));
}
