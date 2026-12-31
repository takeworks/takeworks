//! Fill-in skills: a built-in page filled from typed JSON fields (`fields.json` and `values.json`).
//!
//! Only built-in skills shipped with the app may carry a page (`page.html`). Community skills and
//! folders added from outside can never provide a page.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Library, Result, layout, templates::COLOR};

/// What kind of value a fill-in field accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs, reason = "names match docs/skills.md")]
pub enum FieldKind {
    Text,
    Number,
    Choice,
    Colour,
    Seconds,
    File,
    Files,
    Groups,
}

/// One allowed choice for a [`FieldKind::Choice`] field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceOption {
    /// Value stored in `values.json`.
    pub value: String,
    /// Human-readable label shown in the form.
    pub label: String,
    /// Optional Vietnamese label.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label_vi: String,
}

/// One field declared in a skill's `fields.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Field {
    /// Key in `values.json`.
    pub key: String,
    /// Label shown to people.
    pub label: String,
    /// Optional Vietnamese label.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label_vi: String,
    /// Value type.
    #[serde(rename = "type")]
    pub kind: FieldKind,
    /// One line of help for an agent filling this field.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub help: String,
    /// Default value applied when omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    /// Whether a value must be supplied.
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
    /// Media kinds accepted by `file` or `files` (such as `"video"`, `"image"`, `"audio"`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accept: Vec<String>,
    /// Lower bound for numbers/seconds, or minimum length for text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    /// Upper bound for numbers/seconds, or maximum length for text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// Minimum number of items for `files` or `groups`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_items: Option<usize>,
    /// Maximum number of items for `files` or `groups`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_items: Option<usize>,
    /// Allowed options for `choice`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<ChoiceOption>,
    /// Nested fields for `groups` (for example chapters in a recap).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
}

/// Top-level `fields.json` document inside a built-in skill folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldSpec {
    /// Ordered list of fields shown in the form and given to an agent.
    pub fields: Vec<Field>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 40
        && slug.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Reads `fields.json` from a built-in skill folder when both `fields.json` and `page.html` exist.
pub(crate) fn read_built_in_fields(folder: &Path) -> Result<Option<Vec<Field>>> {
    let page = folder.join(layout::FILL_PAGE);
    let fields_path = folder.join(layout::FIELDS);
    if !page.is_file() || !fields_path.is_file() {
        return Ok(None);
    }
    let bytes = fs::read(fields_path)?;
    let spec: FieldSpec = serde_json::from_slice(&bytes)?;
    Ok(Some(spec.fields))
}

impl Library {
    /// Path to the built-in `page.html` for `slug`, or `None` if not a built-in fill-in skill.
    ///
    /// Never looks in the community folder or the user's own skills folder.
    pub fn built_in_page(&self, slug: &str) -> Option<PathBuf> {
        let slug = layout::todays_slug(slug);
        if !is_valid_slug(slug) {
            return None;
        }
        let page = self.built_in.join(slug).join(layout::FILL_PAGE);
        let fields = self.built_in.join(slug).join(layout::FIELDS);
        if !page.is_file() || !fields.is_file() {
            return None;
        }
        let root = self.built_in.canonicalize().ok()?;
        let real = page.canonicalize().ok()?;
        real.starts_with(&root).then_some(real)
    }

    /// Reads the field definitions of a built-in fill-in skill.
    pub fn built_in_fields(&self, slug: &str) -> Result<Option<Vec<Field>>> {
        let slug = layout::todays_slug(slug);
        if self.built_in_page(slug).is_none() {
            return Ok(None);
        }
        read_built_in_fields(&self.built_in.join(slug))
    }
}

/// Validates `raw` values against `fields`, fills in defaults, and preserves any unknown keys.
///
/// Returns a plain human-readable error message when any value fails validation.
pub fn validate_values(fields: &[Field], raw: &Map<String, Value>) -> std::result::Result<Map<String, Value>, String> {
    let mut out = raw.clone();
    for field in fields {
        let value = match out.get(&field.key) {
            Some(Value::Null) | None => field.default.clone(),
            Some(existing) => Some(existing.clone()),
        };
        let Some(value) = value else {
            if field.required {
                return Err(format!("{} is required", field.label));
            }
            out.remove(&field.key);
            continue;
        };
        let checked = validate_field(field, value)?;
        if let Some(checked) = checked {
            out.insert(field.key.clone(), checked);
        } else {
            out.remove(&field.key);
        }
    }
    Ok(out)
}

fn validate_field(field: &Field, value: Value) -> std::result::Result<Option<Value>, String> {
    match field.kind {
        FieldKind::Text => validate_text(field, value),
        FieldKind::Number | FieldKind::Seconds => validate_number(field, value),
        FieldKind::Choice => validate_choice(field, value),
        FieldKind::Colour => validate_colour(field, value),
        FieldKind::File => validate_file(field, value),
        FieldKind::Files => validate_files(field, value),
        FieldKind::Groups => validate_groups(field, value),
    }
}

fn validate_text(field: &Field, value: Value) -> std::result::Result<Option<Value>, String> {
    let text = value.as_str().ok_or_else(|| format!("{} must be text", field.label))?.trim().to_owned();
    if text.is_empty() {
        return if field.required { Err(format!("{} is required", field.label)) } else { Ok(None) };
    }
    let len = text.chars().count();
    if let Some(min) = field.min
        && (len as f64) < min
    {
        return Err(format!("{} must be at least {} characters", field.label, min as usize));
    }
    if let Some(max) = field.max
        && (len as f64) > max
    {
        return Err(format!("{} must be at most {} characters", field.label, max as usize));
    }
    Ok(Some(Value::String(text)))
}

fn validate_number(field: &Field, value: Value) -> std::result::Result<Option<Value>, String> {
    let number = value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        .filter(|n| n.is_finite())
        .ok_or_else(|| format!("{} must be a number", field.label))?;
    if let Some(min) = field.min
        && number < min
    {
        return Err(format!("{} must be at least {min}", field.label));
    }
    if let Some(max) = field.max
        && number > max
    {
        return Err(format!("{} must be at most {max}", field.label));
    }
    Ok(Some(Value::from(number)))
}

fn validate_choice(field: &Field, value: Value) -> std::result::Result<Option<Value>, String> {
    let chosen = value.as_str().ok_or_else(|| format!("{} must be one of the choices", field.label))?.trim();
    if chosen.is_empty() {
        return if field.required { Err(format!("{} is required", field.label)) } else { Ok(None) };
    }
    if !field.options.is_empty() && !field.options.iter().any(|opt| opt.value == chosen) {
        let allowed: Vec<&str> = field.options.iter().map(|opt| opt.value.as_str()).collect();
        return Err(format!("{} must be one of: {}", field.label, allowed.join(", ")));
    }
    Ok(Some(Value::String(chosen.to_owned())))
}

fn validate_colour(field: &Field, value: Value) -> std::result::Result<Option<Value>, String> {
    let text = value.as_str().ok_or_else(|| format!("{} must be a #RRGGBB colour", field.label))?.trim();
    if text.is_empty() {
        return if field.required { Err(format!("{} is required", field.label)) } else { Ok(None) };
    }
    let valid = COLOR.find(text).is_some_and(|m| m.as_str() == text);
    if !valid {
        return Err(format!("{} must be a #RRGGBB colour", field.label));
    }
    Ok(Some(Value::String(text.to_uppercase())))
}

fn validate_file(field: &Field, value: Value) -> std::result::Result<Option<Value>, String> {
    match &value {
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                if field.required { Err(format!("{} is required", field.label)) } else { Ok(None) }
            } else {
                Ok(Some(Value::String(trimmed.to_owned())))
            }
        }
        Value::Object(map) => {
            let id = map.get("id").and_then(Value::as_str).map(str::trim).unwrap_or_default();
            if id.is_empty() {
                return if field.required { Err(format!("{} is required", field.label)) } else { Ok(None) };
            }
            if let Some(from) = map.get("from").and_then(Value::as_f64)
                && (!from.is_finite() || from < 0.0)
            {
                return Err(format!("{} start time must be 0 or greater", field.label));
            }
            if let Some(to) = map.get("to").and_then(Value::as_f64) {
                let from = map.get("from").and_then(Value::as_f64).unwrap_or(0.0);
                if !to.is_finite() || to <= from {
                    return Err(format!("{} end time must be after start time", field.label));
                }
            }
            Ok(Some(value))
        }
        _ => Err(format!("{} must be a file reference", field.label)),
    }
}

fn validate_files(field: &Field, value: Value) -> std::result::Result<Option<Value>, String> {
    match &value {
        Value::Array(items) => {
            let cleaned: Vec<Value> = items
                .iter()
                .filter(|item| match item {
                    Value::String(s) => !s.trim().is_empty(),
                    Value::Object(m) => m.get("id").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()),
                    _ => false,
                })
                .cloned()
                .collect();
            if cleaned.is_empty() {
                return if field.required { Err(format!("{} is required", field.label)) } else { Ok(None) };
            }
            if let Some(min) = field.min_items
                && cleaned.len() < min
            {
                return Err(format!("{} needs at least {min} files", field.label));
            }
            if let Some(max) = field.max_items
                && cleaned.len() > max
            {
                return Err(format!("{} accepts at most {max} files", field.label));
            }
            Ok(Some(Value::Array(cleaned)))
        }
        Value::Object(map) => {
            let folder = map.get("folder").and_then(Value::as_str).map(str::trim).unwrap_or_default();
            let files = map.get("files").and_then(Value::as_array);
            let count = files.map_or(0, Vec::len);
            if folder.is_empty() && count == 0 {
                return if field.required { Err(format!("{} is required", field.label)) } else { Ok(None) };
            }
            // When only explicit files (no folder) are given, check item count now.
            if folder.is_empty()
                && let Some(min) = field.min_items
                && count < min
            {
                return Err(format!("{} needs at least {min} files", field.label));
            }
            if let Some(max) = field.max_items
                && count > max
            {
                return Err(format!("{} accepts at most {max} files", field.label));
            }
            Ok(Some(value))
        }
        _ => Err(format!("{} must be a folder or list of files", field.label)),
    }
}

fn validate_groups(field: &Field, value: Value) -> std::result::Result<Option<Value>, String> {
    let items = value.as_array().ok_or_else(|| format!("{} must be a list", field.label))?;
    if items.is_empty() {
        return if field.required { Err(format!("{} is required", field.label)) } else { Ok(None) };
    }
    if let Some(min) = field.min_items
        && items.len() < min
    {
        return Err(format!("{} needs at least {min} items", field.label));
    }
    if let Some(max) = field.max_items
        && items.len() > max
    {
        return Err(format!("{} accepts at most {max} items", field.label));
    }
    let mut validated = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let map = item.as_object().ok_or_else(|| format!("{} item {} must be an object", field.label, idx + 1))?;
        let checked =
            validate_values(&field.fields, map).map_err(|reason| format!("{} #{}: {reason}", field.label, idx + 1))?;
        validated.push(Value::Object(checked));
    }
    Ok(Some(Value::Array(validated)))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn sample_fields() -> Vec<Field> {
        serde_json::from_value(json!([
            { "key": "title", "label": "Title", "type": "text", "default": "2026", "max": 20 },
            { "key": "length", "label": "Length", "type": "seconds", "default": 12, "min": 10, "max": 15 },
            { "key": "frame", "label": "Frame", "type": "choice", "default": "9x16",
              "options": [{"value": "9x16", "label": "Portrait"}, {"value": "16x9", "label": "Landscape"}] },
            { "key": "accent", "label": "Accent", "type": "colour", "default": "#E4572E" },
            { "key": "tiles", "label": "Photos", "type": "files", "required": true, "min_items": 6 },
            { "key": "chapters", "label": "Chapters", "type": "groups", "fields": [
                { "key": "heading", "label": "Heading", "type": "text", "required": true },
                { "key": "seconds", "label": "Seconds", "type": "seconds", "default": 6, "min": 2, "max": 15 }
            ]}
        ]))
        .unwrap()
    }

    #[test]
    fn fills_defaults_validates_groups_and_keeps_unknown_keys() {
        let fields = sample_fields();
        let raw = json!({
            "tiles": ["a", "b", "c", "d", "e", "f"],
            "chapters": [{ "heading": "Spring", "extra_nested": 42 }],
            "future_flag": true
        });
        let out = validate_values(&fields, raw.as_object().unwrap()).unwrap();
        assert_eq!(out["title"], "2026");
        assert_eq!(out["length"], 12.0);
        assert_eq!(out["frame"], "9x16");
        assert_eq!(out["accent"], "#E4572E");
        assert_eq!(out["future_flag"], true);
        assert_eq!(out["chapters"][0]["seconds"], 6.0);
        assert_eq!(out["chapters"][0]["extra_nested"], 42);
    }

    #[test]
    fn rejects_invalid_values_with_plain_reason() {
        let fields = sample_fields();
        let too_short = json!({ "tiles": ["a", "b", "c", "d", "e", "f"], "length": 5 });
        assert!(validate_values(&fields, too_short.as_object().unwrap()).unwrap_err().contains("at least 10"));

        let bad_frame = json!({ "tiles": ["a", "b", "c", "d", "e", "f"], "frame": "4x3" });
        assert!(validate_values(&fields, bad_frame.as_object().unwrap()).unwrap_err().contains("9x16, 16x9"));

        let too_few = json!({ "tiles": ["a", "b"] });
        assert!(validate_values(&fields, too_few.as_object().unwrap()).unwrap_err().contains("at least 6"));

        let bad_group = json!({ "tiles": ["a", "b", "c", "d", "e", "f"], "chapters": [{}] });
        assert!(validate_values(&fields, bad_group.as_object().unwrap()).unwrap_err().contains("Heading is required"));
    }

    #[test]
    fn only_built_in_skills_may_carry_a_page() {
        let dir = tempfile::tempdir().unwrap();
        let built_in = dir.path().join("built-in");
        let community = dir.path().join("community");
        let user = dir.path().join("user");
        for (root, slug) in
            [(&built_in, "wall"), (&community, "evil"), (&community, "wall"), (&user.join("skills"), "own-evil")]
        {
            let folder = root.join(slug);
            fs::create_dir_all(&folder).unwrap();
            fs::write(
                folder.join("SKILL.md"),
                format!("---\nname: Test\ndescription: Test\n---\n## Look\n{}\n", root.display()),
            )
            .unwrap();
            fs::write(folder.join("page.html"), "<html></html>").unwrap();
            fs::write(folder.join("fields.json"), r#"{"fields":[{"key":"title","label":"Title","type":"text"}]}"#)
                .unwrap();
        }
        let lib = Library::new(&built_in, &user).with_community(&community);
        assert!(lib.built_in_page("wall").is_some());
        assert!(lib.built_in_page("evil").is_none());
        assert!(lib.built_in_page("own-evil").is_none());
        assert!(lib.built_in_page("../evil").is_none());

        let templates = lib.templates().unwrap();
        let find = |slug: &str| templates.iter().find(|t| t.slug == slug).unwrap();
        assert!(find("wall").fields.is_some());
        assert_eq!(find("wall").look, built_in.display().to_string(), "the site cannot replace it");
        assert!(find("evil").fields.is_none());
        assert!(find("own-evil").fields.is_none());
    }
}
