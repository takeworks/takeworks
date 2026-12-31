//! Just enough XML to write a timeline.

use std::fmt::Write;

/// An element with its attributes, and either text or other elements in it.
#[derive(Debug, Default)]
pub(super) struct Element {
    name: &'static str,
    attributes: Vec<(&'static str, String)>,
    text: String,
    children: Vec<Element>,
}

impl Element {
    /// An empty element.
    pub fn new(name: &'static str) -> Self {
        Self { name, ..Self::default() }
    }

    /// An element with text.
    pub fn text(name: &'static str, text: impl ToString) -> Self {
        Self { name, text: text.to_string(), ..Self::default() }
    }

    /// Adds an attribute.
    pub fn with(mut self, name: &'static str, value: impl ToString) -> Self {
        self.attributes.push((name, value.to_string()));
        self
    }

    /// Adds an element inside this one, after the others.
    pub fn child(mut self, child: Self) -> Self {
        self.children.push(child);
        self
    }

    /// Adds elements inside this one, after the others.
    pub fn children(mut self, children: impl IntoIterator<Item = Self>) -> Self {
        self.children.extend(children);
        self
    }

    /// Writes it with two spaces for every level.
    pub fn write(&self, out: &mut String, level: usize) {
        let indent = "  ".repeat(level);
        let _ = write!(out, "{indent}<{}", self.name);
        for (name, value) in &self.attributes {
            let _ = write!(out, " {name}=\"{}\"", escape(value).replace('"', "&quot;"));
        }
        if self.children.is_empty() && self.text.is_empty() {
            out.push_str(" />\n");
            return;
        }
        let _ = write!(out, ">{}", escape(&self.text));
        if !self.children.is_empty() {
            out.push('\n');
            self.children.iter().for_each(|child| child.write(out, level + 1));
            out.push_str(&indent);
        }
        let _ = writeln!(out, "</{}>", self.name);
    }
}

fn escape(text: &str) -> String {
    // characters XML does not allow at all
    let allowed = text.chars().filter(|c| !c.is_control() || "\t\n\r".contains(*c));
    allowed.collect::<String>().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
