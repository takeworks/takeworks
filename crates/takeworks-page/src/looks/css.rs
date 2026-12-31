//! The CSS of each look. The files in `assets` hold it with two kinds of gaps: `@(150)` is a size
//! that grows with the frame, `$(name)` a value worked out here.

use std::{fmt::Write, sync::LazyLock};

use regex::{Captures, Regex};
use takeworks_video::Frame;

use super::Look;
use crate::text::px;

static GAP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"@\((\d+)\)|\$\(([a-z_]+)\)").unwrap());

const BASE: &str = include_str!("../assets/look-base.css");
const SLAM: &str = include_str!("../assets/look-slam.css");
const EDITORIAL: &str = include_str!("../assets/look-editorial.css");
const LEAK: &str = include_str!("../assets/look-leak.css");
const BOARD: &str = include_str!("../assets/look-board.css");

/// The frame and what depends on its shape.
#[derive(Clone, Copy)]
pub(super) struct Canvas {
    pub width: i64,
    pub height: i64,
    /// Whether words keep clear of the buttons of the video apps.
    pub safe: bool,
}

/// Where the board, the picture and the captions of [`Look::Board`] go, in px.
pub(super) struct BoardPlace {
    board: [i64; 3],
    pub rows: i64,
    picture: [i64; 3],
    captions: [i64; 3],
}

impl Canvas {
    pub fn new(frame: Frame, safe: bool) -> Self {
        Self { width: frame.width.into(), height: frame.height.into(), safe }
    }

    #[allow(clippy::cast_precision_loss, reason = "sizes in px")]
    pub fn tallness(self) -> f64 {
        self.height as f64 / self.width as f64
    }

    #[allow(clippy::cast_precision_loss, reason = "sizes in px")]
    fn wideness(self) -> f64 {
        self.width as f64 / self.height as f64
    }

    fn is_wide(self) -> bool {
        self.wideness() >= 1.2
    }

    #[allow(clippy::cast_precision_loss, reason = "sizes in px")]
    fn down(self, part: f64) -> i64 {
        px(self.height as f64 * part)
    }

    /// Side by side in a wide frame, stacked in the others.
    #[allow(clippy::cast_precision_loss, reason = "sizes in px")]
    pub fn board(self) -> BoardPlace {
        let (w, h) = (self.width, self.height);
        if self.is_wide() {
            let size = self.down(0.82);
            let x = w - 60 - size;
            return BoardPlace {
                board: [60, self.down(0.16), x - 120],
                rows: 3,
                picture: [x, (h - size).div_euclid(2), size],
                captions: [60, self.down(0.12), x - 120],
            };
        }
        let tall = self.tallness();
        let rows = if tall > 1.3 { 3 } else { 2 };
        let top = if self.safe {
            218
        } else if tall > 1.6 {
            120
        } else {
            44
        };
        let width = w - 120;
        let board_height = px(rows as f64 * (width as f64 / 11.0) * 1.36);
        let caption_height = if tall > 1.6 { 170 } else { 150 };
        let floor = if self.safe {
            1430
        } else if tall > 1.6 {
            h - self.down(0.1)
        } else {
            h - 72
        };
        let below = top + board_height + 28;
        let size = width.min(floor - caption_height - below);
        BoardPlace {
            board: [60, top, width],
            rows,
            picture: [(w - size).div_euclid(2), below, size],
            captions: [60, h - floor, width],
        }
    }
}

fn fill(css: &str, scale: f64, values: &[(&str, String)]) -> String {
    let gap = |found: &Captures| match (found.get(1), found.get(2)) {
        (Some(size), _) => px(size.as_str().parse::<f64>().unwrap_or_default() * scale).to_string(),
        (_, Some(name)) => {
            values.iter().find(|(known, _)| *known == name.as_str()).map(|(_, value)| value.clone()).unwrap_or_default()
        }
        _ => String::new(),
    };
    GAP.replace_all(css.trim_end(), gap).into_owned()
}

/// The whole style sheet of a look.
#[allow(clippy::cast_precision_loss, reason = "sizes in px")]
pub(super) fn css(look: Look, canvas: Canvas) -> String {
    let (w, h, wide) = (canvas.width, canvas.height, canvas.is_wide());
    let scale = w.min(h) as f64 / 1080.0;
    let edge = if wide { 70 } else { 60 };
    let top = match () {
        () if wide => 54,
        () if canvas.safe => 218,
        () if canvas.tallness() > 1.2 => 84,
        () => 40,
    };
    let mut out = String::new();
    for (name, (_, file)) in look.font_names().iter().zip(look.fonts()) {
        let _ = write!(out, "@font-face{{font-family:{name};font-weight:100 900;src:url(kit/{file})}}");
    }
    let number = |n: i64| n.to_string();
    let base = [
        ("low", number(canvas.down(if canvas.safe { 0.7 } else { 0.75 }))),
        ("edge", number(edge)),
        ("top", number(top)),
        ("width", number(if wide { px(w as f64 * 0.5) } else { w - 2 * edge })),
    ];
    let align = ("align", if wide { "left" } else { "center" }.to_owned());
    let caption = |wide_size: f64, size: f64| ("caption", number(px(if wide { wide_size } else { size } * scale)));
    let (css, values) = match look {
        Look::Slam => (SLAM, vec![align, caption(118.0, 150.0)]),
        Look::Editorial => (EDITORIAL, vec![caption(46.0, 50.0)]),
        Look::Leak => (
            LEAK,
            vec![
                align,
                caption(84.0, 96.0),
                ("side", if wide { "0" } else { "auto" }.to_owned()),
                ("grain", noise("0.9", false)),
                ("worn", noise(".16 .7", true)),
            ],
        ),
        Look::Board => {
            let place = canvas.board();
            let size = if w > h { 52.0 } else { 58.0 };
            let values = vec![
                ("board_x", number(place.board[0])),
                ("board_y", number(place.board[1])),
                ("board_width", number(place.board[2])),
                ("picture_x", number(place.picture[0])),
                ("picture_y", number(place.picture[1])),
                ("picture_size", number(place.picture[2])),
                ("caption_x", number(place.captions[0])),
                ("caption_bottom", number(place.captions[1])),
                ("caption_width", number(place.captions[2])),
                ("caption", number(px(size * scale))),
                ("source_bottom", number((place.captions[1] - 70).max(14))),
            ];
            (BOARD, values)
        }
    };
    format!("{out}\n{}\n{}", fill(BASE, scale, &base), fill(css, scale, &values))
}

/// A still noise tile. `worn` makes holes that eat into letters.
fn noise(size: &str, worn: bool) -> String {
    let tone = if worn {
        "<feColorMatrix values='0 0 0 0 .13 0 0 0 0 .08 0 0 0 0 .04 0 0 0 -7 2.95'/>"
    } else {
        "<feColorMatrix type='saturate' values='0'/>"
    };
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='240' height='240'><filter id='n' x='0' y='0' width='100%' height='100%'><feTurbulence type='fractalNoise' baseFrequency='{size}' numOctaves='3' seed='7' stitchTiles='stitch'/>{tone}</filter><rect width='240' height='240' filter='url(#n)'/></svg>"
    );
    format!("url(\"data:image/svg+xml,{}\")", svg.replace('#', "%23").replace('<', "%3C").replace('>', "%3E"))
}
