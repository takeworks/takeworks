//! Simple objects that lie on the picture.

use std::sync::LazyLock;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::{Color, Item, Kind, Media, Refused, is_nothing, text::WHITE};

/// The shortest and the longest side, and the thinnest and the thickest line, in pixels of a frame whose shorter side
/// has 1080.
const SIDES: (f64, f64) = (8.0, 4000.0);
const LINES: (f64, f64) = (1.0, 200.0);

/// An object has no file. This stands in for one.
pub(crate) static NO_FILE: LazyLock<Media> = LazyLock::new(|| Media { kind: Kind::Shape, ..Media::default() });

/// What is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Figure {
    /// A box. How round its corners are is a value of the item, as for a photo.
    #[default]
    Rectangle,
    /// A circle, or an ellipse when its sides differ.
    Circle,
    /// A straight line from left to right. It is turned to point somewhere else.
    Line,
    /// The same with a head at its right end.
    Arrow,
    /// Three corners, one of them at the top.
    Triangle,
    /// A square on its corner.
    Diamond,
    /// Six corners, two of them at the sides.
    Hexagon,
    /// Five points.
    Star,
    /// A speech bubble. Its tail is at the bottom left.
    Bubble,
}

/// How an edge or a line is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dash {
    /// In one go.
    #[default]
    Solid,
    /// Short strokes.
    Dashed,
    /// Round dots.
    Dotted,
}

impl Dash {
    fn is_solid(&self) -> bool {
        *self == Self::Solid
    }
}

impl Figure {
    /// All of them, in the order they are offered.
    pub const ALL: [Self; 9] = [
        Self::Rectangle,
        Self::Circle,
        Self::Triangle,
        Self::Diamond,
        Self::Hexagon,
        Self::Star,
        Self::Bubble,
        Self::Line,
        Self::Arrow,
    ];

    /// Whether it is only a line, with nothing inside.
    pub fn is_line(self) -> bool {
        matches!(self, Self::Line | Self::Arrow)
    }
}

/// An object. Its middle is at the place of the item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shape {
    /// What it is.
    pub figure: Figure,
    /// The colour inside.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    /// A second colour the inside goes over to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_to: Option<Color>,
    /// The way from the first colour to the second one, in degrees. 0 is to the right, 90 is down.
    #[serde(skip_serializing_if = "is_nothing")]
    pub fill_angle: f64,
    /// The colour of its edge, or of the line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge: Option<Color>,
    /// How thick the edge or the line is, in pixels of a frame whose shorter side has 1080. An edge lies inside.
    pub thick: f64,
    /// How that edge or line is drawn.
    #[serde(skip_serializing_if = "Dash::is_solid")]
    pub dash: Dash,
    /// The colour of a soft shadow under it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub under: Option<Color>,
    /// How wide it is, in the same pixels.
    pub wide: f64,
    /// How tall it is. For a line it does not matter.
    pub tall: f64,
    /// Fields of a newer version.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for Shape {
    fn default() -> Self {
        Self::new(Figure::default())
    }
}

impl Shape {
    /// One as it is when it is new.
    pub fn new(figure: Figure) -> Self {
        let (fill, edge) = if figure.is_line() { (None, Some(WHITE)) } else { (Some(WHITE), None) };
        let (wide, tall) = match figure {
            Figure::Rectangle => (560.0, 320.0),
            Figure::Circle | Figure::Triangle | Figure::Diamond | Figure::Star => (360.0, 360.0),
            Figure::Hexagon => (400.0, 346.0),
            Figure::Bubble => (560.0, 360.0),
            Figure::Line | Figure::Arrow => (520.0, SIDES.0),
        };
        Self {
            figure,
            fill,
            fill_to: None,
            fill_angle: 0.0,
            edge,
            thick: 12.0,
            dash: Dash::Solid,
            under: None,
            wide,
            tall,
            other: Map::new(),
        }
    }

    /// Puts everything within what can be drawn, and leaves something to see.
    fn tidy(&mut self) {
        let within = |n: f64, (least, most): (f64, f64)| if n.is_finite() { n.clamp(least, most) } else { least };
        self.wide = within(self.wide, SIDES);
        self.tall = within(self.tall, SIDES);
        self.thick = within(self.thick, LINES);
        self.fill_angle = if self.fill_angle.is_finite() { self.fill_angle.rem_euclid(360.0) } else { 0.0 };
        if self.figure.is_line() {
            self.fill = None;
            self.edge = self.edge.or(Some(WHITE));
        } else if self.fill.is_none() && self.edge.is_none() {
            self.edge = Some(WHITE);
        }
        if self.fill.is_none() {
            self.fill_to = None;
        }
    }
}

/// What changes about an object. What is missing stays as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShapeLook {
    /// Something else. Its colours stay.
    pub figure: Option<Figure>,
    /// The colour inside. `null`: nothing is inside.
    #[serde(deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub fill: Option<Option<Color>>,
    /// A second colour the inside goes over to. `null`: one colour.
    #[serde(deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub fill_to: Option<Option<Color>>,
    /// The way from the first colour to the second one, in degrees. 0 is to the right, 90 is down.
    pub fill_angle: Option<f64>,
    /// The colour of the edge or the line. `null`: no edge.
    #[serde(deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub edge: Option<Option<Color>>,
    /// How thick the edge or the line is.
    pub thick: Option<f64>,
    /// How that edge or line is drawn.
    pub dash: Option<Dash>,
    /// The colour of a soft shadow under it. `null`: no shadow.
    #[serde(deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub under: Option<Option<Color>>,
    /// How wide it is.
    pub wide: Option<f64>,
    /// How tall it is.
    pub tall: Option<f64>,
}

/// Tells `null` from nothing at all.
fn given<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Option<Color>>, D::Error> {
    Option::deserialize(deserializer).map(Some)
}

impl ShapeLook {
    pub(crate) fn change(&self, item: &mut Item) -> Result<(), Refused> {
        if *self == Self::default() {
            return Ok(());
        }
        let shape = item.shape.as_mut().ok_or(Refused::NoShape)?;
        shape.figure = self.figure.unwrap_or(shape.figure);
        shape.fill = self.fill.unwrap_or(shape.fill);
        shape.fill_to = self.fill_to.unwrap_or(shape.fill_to);
        shape.fill_angle = self.fill_angle.unwrap_or(shape.fill_angle);
        shape.edge = self.edge.unwrap_or(shape.edge);
        shape.dash = self.dash.unwrap_or(shape.dash);
        shape.under = self.under.unwrap_or(shape.under);
        shape.thick = self.thick.unwrap_or(shape.thick);
        shape.wide = self.wide.unwrap_or(shape.wide);
        shape.tall = self.tall.unwrap_or(shape.tall);
        shape.tidy();
        Ok(())
    }
}
