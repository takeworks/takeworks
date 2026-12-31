//! One change the user made by hand on the picture.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use takeworks_timeline::Key;

/// A change to one element of the page, or to every caption. The short names are the ones the
/// page script reads, and the ones old videos were saved with.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Edit {
    /// `cap` for every caption, else an id made by the editor.
    #[serde(rename = "i")]
    pub id: String,
    /// `text`, `picture`, `visuals` or `captions`.
    #[serde(rename = "k")]
    pub kind: String,
    /// Where the element is: an anchor, then child positions.
    #[serde(rename = "p", skip_serializing_if = "Option::is_none")]
    pub path: Option<Vec<Value>>,
    /// Tag name.
    #[serde(rename = "g", skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// Class names.
    #[serde(rename = "l", skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    /// The first words the element had, to find it again after the page changed.
    #[serde(rename = "d", skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// Name shown in the editor.
    pub label: String,
    /// Moved right, in px.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<Number>,
    /// Moved down, in px.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<Number>,
    /// Size, 1 is unchanged.
    #[serde(rename = "s", skip_serializing_if = "Option::is_none")]
    pub scale: Option<Number>,
    /// Turned, in degrees.
    #[serde(rename = "r", skip_serializing_if = "Option::is_none")]
    pub rotation: Option<Number>,
    /// How much of it is seen, from 0 to 1. It multiplies with what the page does.
    #[serde(rename = "o", skip_serializing_if = "Option::is_none")]
    pub opacity: Option<Number>,
    /// `x`, `y`, `s`, `r` and `o` when they change over time. The points are counted in pictures from the start of the
    /// scene, so they stay with it when the scenes before it get longer. The page script says what is between them.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub keys: BTreeMap<String, Vec<Key>>,
    /// Corner radius, in px.
    #[serde(rename = "b", skip_serializing_if = "Option::is_none")]
    pub radius: Option<Number>,
    /// New words.
    #[serde(rename = "t", skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// New colour.
    #[serde(rename = "m", skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    /// New colours of single parts, when it is made of several.
    #[serde(rename = "cs", skip_serializing_if = "Option::is_none")]
    pub part_colours: Option<Vec<PartColour>>,
    /// New font.
    #[serde(rename = "f", skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// New alignment.
    #[serde(rename = "a", skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    /// New picture.
    #[serde(rename = "u", skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// 1 when hidden.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden: Option<Value>,
    /// Switches the editor keeps for itself.
    #[serde(rename = "v", skip_serializing_if = "Option::is_none")]
    pub v: Option<Value>,
    /// Switches the editor keeps for itself.
    #[serde(rename = "n", skip_serializing_if = "Option::is_none")]
    pub n: Option<Value>,
    /// Centre of the element, in px.
    #[serde(rename = "c", skip_serializing_if = "Option::is_none")]
    pub centre: Option<Value>,
    /// How it looks beyond that.
    #[serde(flatten)]
    pub style: EditStyle,
    /// Anything an older or newer version stored, kept as it is.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// How an element looks beyond its colour, font and place. What is missing stays as the page has it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditStyle {
    /// How heavy the letters are, from 100 to 900.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<Number>,
    /// Whether the letters lean.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    /// Whether all letters are capitals. `false`: as they were typed, whatever the page does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upper: Option<bool>,
    /// Room between letters, as a part of their size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<Number>,
    /// From one line to the next, as a part of their size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leading: Option<Number>,
    /// The colour of an edge around the letters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<String>,
    /// How thick that edge is, in px.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline_width: Option<Number>,
    /// The colour of a box behind the words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plate: Option<String>,
    /// The colour of a soft shadow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<String>,
    /// The colour of an edge around a photo or a shape. It lies inside.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border: Option<String>,
    /// How thick that edge is, in px.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<Number>,
    /// How blurred it is, in px.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blur: Option<Number>,
    /// Darker or lighter, from -1 to 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<Number>,
    /// Flatter or stronger, from -1 to 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contrast: Option<Number>,
    /// From no colours to strong ones, from -1 to 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saturation: Option<Number>,
    /// Whether left and right change places.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mirror_x: Option<bool>,
    /// Whether up and down change places.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mirror_y: Option<bool>,
}

/// One of the colours an element is made of.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PartColour {
    /// `f` for the fill, `e` for the edge, `t` for words.
    #[serde(rename = "k")]
    pub kind: String,
    /// Child positions of the parts that have it, from the element. Empty: the element itself.
    pub at: Vec<String>,
    /// The new colour.
    #[serde(rename = "m")]
    pub colour: String,
    /// It is a gradient and stays one: it only takes the hue. How see-through its stops are is kept.
    #[serde(rename = "g", default, skip_serializing_if = "std::ops::Not::not")]
    pub gradient: bool,
}
