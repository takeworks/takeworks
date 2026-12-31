//! Templates, projects and style lines.

use serde::Deserialize;
use serde_json::{Map, Value, json};
use takeworks_library::{ChosenTemplate, add_templates};

use crate::{Call, Error, Reply, reply};

pub(crate) fn call(name: &str, call: &Call) -> Option<Reply> {
    Some(match name {
        "templates" => templates(call),
        "tagged_templates" => tagged(call),
        "add_templates" => add(call),
        "template_page" => template_page(call),
        "projects" => call.library.projects().map_err(Error::from).and_then(reply),
        "shared_style" => call.library.shared_style().map_err(Error::from).and_then(reply),
        "project_choices" => project_choices(call),
        _ => return None,
    })
}

/// By slug, in the order they are shown.
fn templates(call: &Call) -> Reply {
    let mut found = Map::new();
    for template in call.library.templates()? {
        found.insert(template.slug.clone(), reply(template)?);
    }
    Ok(Value::Object(found))
}

fn tagged(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        text: String,
    }
    let (text, templates) = call.library.tagged_templates(&call.read::<Input>()?.text)?;
    reply((text, templates))
}

fn add(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        in_use: Vec<ChosenTemplate>,
        new: Vec<ChosenTemplate>,
    }
    let Input { in_use, new } = call.read()?;
    reply(add_templates(in_use, &new))
}

fn template_page(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        template: ChosenTemplate,
    }
    let page = call.library.template_page(&call.read::<Input>()?.template);
    Ok(page.map_or(Value::Null, |page| json!(page.to_string_lossy())))
}

fn project_choices(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        project: Option<String>,
        templates: Vec<ChosenTemplate>,
        skip_style: bool,
    }
    let Input { project, templates, skip_style } = call.read()?;
    reply(call.library.project_choices(project.as_deref(), &templates, skip_style)?)
}
