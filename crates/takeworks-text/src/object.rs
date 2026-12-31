//! Simple objects as pictures. The window draws the same shapes with the same numbers, see `parts/by-hand/drawing.tsx`.

use takeworks_timeline::{Color, Dash, Figure, Shape};
use tiny_skia::{
    FillRule, GradientStop, LineCap, LinearGradient, Paint, Path, PathBuilder, Pixmap, Point, Rect, SpreadMode, Stroke,
    StrokeDash, Transform,
};

use crate::{Error, LONGEST, ROOM, paint, rounded, shadow};

/// How long the head of an arrow is: a part of its thickness, and what every arrow has, in pixels of a frame whose
/// shorter side has 1080.
const HEAD: (f32, f32) = (2.6, 14.0);
/// How far the head reaches to each side, as a part of its length.
const WING: f32 = 0.62;
/// How far the line reaches into the head.
const NECK: f32 = 0.8;
/// The shadow of an object is the one of letters of this size, in the same pixels.
const SHADOW: f32 = 240.0;
/// Strokes and the gaps between them, as parts of the thickness.
const DASHED: [f32; 2] = [2.5, 1.5];
/// Dots are strokes of nearly no length with round ends.
const DOTTED: [f32; 2] = [0.01, 1.9];
/// An edge takes at most this part of the shorter half side of something with corners.
const DEEPEST: f32 = 0.3;

const TRIANGLE: &[(f32, f32)] = &[(0.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
const DIAMOND: &[(f32, f32)] = &[(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)];
const HEXAGON: &[(f32, f32)] = &[(-0.5, -1.0), (0.5, -1.0), (1.0, 0.0), (0.5, 1.0), (-0.5, 1.0), (-1.0, 0.0)];
const STAR: &[(f32, f32)] = &[
    (0.0, -1.0),
    (0.278, -0.297),
    (1.0, -0.236),
    (0.45, 0.259),
    (0.618, 1.0),
    (0.0, 0.603),
    (-0.618, 1.0),
    (-0.45, 0.259),
    (-1.0, -0.236),
    (-0.278, -0.297),
];
const BUBBLE: &[(f32, f32)] =
    &[(-1.0, -1.0), (1.0, -1.0), (1.0, 0.62), (-0.2, 0.62), (-0.62, 1.0), (-0.56, 0.62), (-1.0, 0.62)];

/// The corners of what has some, for half sides of 1.
fn corners(figure: Figure) -> Option<&'static [(f32, f32)]> {
    match figure {
        Figure::Triangle => Some(TRIANGLE),
        Figure::Diamond => Some(DIAMOND),
        Figure::Hexagon => Some(HEXAGON),
        Figure::Star => Some(STAR),
        Figure::Bubble => Some(BUBBLE),
        Figure::Rectangle | Figure::Circle | Figure::Line | Figure::Arrow => None,
    }
}

/// Starts at the right, as the one of the window does, so that dashes begin at the same place.
fn ellipse(x: f32, y: f32) -> Option<Path> {
    const HANDLE: f32 = 0.552_284_8;
    let (a, b) = (x * HANDLE, y * HANDLE);
    let mut path = PathBuilder::new();
    path.move_to(x, 0.0);
    path.cubic_to(x, b, a, y, 0.0, y);
    path.cubic_to(-a, y, -x, b, -x, 0.0);
    path.cubic_to(-x, -b, -a, -y, 0.0, -y);
    path.cubic_to(a, -y, x, -b, x, 0.0);
    path.close();
    path.finish()
}

/// Something with corners, every side of it moved inwards by `less`. `round`: from 0 to 1.
fn with_corners(corners: &[(f32, f32)], (x, y): (f32, f32), less: f32, round: f32) -> Option<Path> {
    let count = corners.len();
    let at: Vec<Point> = corners.iter().map(|(a, b)| Point::from_xy(a * x, b * y)).collect();
    let toward = |a: Point, b: Point| {
        let long = (b - a).length().max(f32::EPSILON);
        Point::from_xy((b.x - a.x) / long, (b.y - a.y) / long)
    };
    // where the two sides at a corner meet after both were moved
    let inner = |i: usize| {
        let (into, on) = (toward(at[(i + count - 1) % count], at[i]), toward(at[i], at[(i + 1) % count]));
        let turn = into.x * on.y - into.y * on.x;
        if less <= 0.0 || turn.abs() < 1e-4 {
            return at[i];
        }
        let far = less / turn;
        Point::from_xy(at[i].x + (on.x - into.x) * far, at[i].y + (on.y - into.y) * far)
    };
    let at: Vec<Point> = (0..count).map(inner).collect();
    let mut path = PathBuilder::new();
    for i in 0..count {
        let (before, here, after) = (at[(i + count - 1) % count], at[i], at[(i + 1) % count]);
        let cut = round * (before - here).length().min((after - here).length()) / 2.0;
        let (from, to) = (toward(here, before), toward(here, after));
        let (from, to) = ((here.x + from.x * cut, here.y + from.y * cut), (here.x + to.x * cut, here.y + to.y * cut));
        if i == 0 {
            path.move_to(from.0, from.1)
        } else {
            path.line_to(from.0, from.1)
        }
        if cut > 0.0 {
            path.quad_to(here.x, here.y, to.0, to.1);
        }
    }
    path.close();
    path.finish()
}

/// How an edge or a line is drawn. `line_cap`: its ends when it is drawn in one go.
fn stroke(shape: &Shape, width: f32, line_cap: LineCap) -> Stroke {
    let (line_cap, parts) = match shape.dash {
        Dash::Solid => return Stroke { width, line_cap, ..Stroke::default() },
        Dash::Dashed => (LineCap::Butt, DASHED),
        Dash::Dotted => (LineCap::Round, DOTTED),
    };
    let dash = StrokeDash::new(parts.map(|part| part * width).to_vec(), 0.0);
    Stroke { width, line_cap, dash, ..Stroke::default() }
}

/// The colour inside, or the way from one to the other over an object with these half sides.
fn inside(shape: &Shape, (x, y): (f32, f32)) -> Option<Paint<'static>> {
    let color = shape.fill?;
    let Some(to) = shape.fill_to else { return Some(paint(color)) };
    let (down, right) = (shape.fill_angle as f32).to_radians().sin_cos();
    let far = (x * right).abs() + (y * down).abs();
    let end = Point::from_xy(right * far, down * far);
    let stop = |at: f32, Color([red, green, blue]): Color| {
        GradientStop::new(at, tiny_skia::Color::from_rgba8(red, green, blue, 255))
    };
    let stops = vec![stop(0.0, color), stop(1.0, to)];
    let shader =
        LinearGradient::new(Point::from_xy(-end.x, -end.y), end, stops, SpreadMode::Pad, Transform::identity())?;
    Some(Paint { shader, anti_alias: true, ..Paint::default() })
}

/// Draws an object for a frame of this size. Its middle is the middle of the picture. `round`: how round the corners
/// of a box are, from 0 to 1.
pub fn draw_shape(shape: &Shape, round: f64, (width, height): (u32, u32)) -> Result<Pixmap, Error> {
    let unit = width.min(height) as f32 / 1080.0;
    let (x, y) = (shape.wide as f32 * unit / 2.0, shape.tall as f32 * unit / 2.0);
    let (x, y) = (x.min(LONGEST / 2.0), y.min(LONGEST / 2.0));
    let is_line = shape.figure.is_line();
    let thick = shape.thick as f32 * unit;
    let head = if shape.figure == Figure::Arrow { (HEAD.0 * thick + HEAD.1 * unit).min(2.0 * x) } else { 0.0 };
    let thick = if is_line { thick } else { thick.min(x.min(y)) };
    let tall = if is_line { (thick / 2.0).max(head * WING) } else { y };
    // the room for a shadow is even, so that everything else stays on the same pixels
    let soft = shape.under.map_or(0, |_| (shadow::reach(SHADOW * unit) / 2.0).ceil() as u32 * 2);
    let half = |side: f32| (side + ROOM).ceil() as u32 + soft;
    let mut pixels = Pixmap::new(half(x) * 2, half(tall) * 2).ok_or(Error::NotDrawn)?;
    let middle = Transform::from_translate(half(x) as f32, half(tall) as f32);
    let finish = |pixels: Pixmap| match shape.under {
        Some(color) => shadow::under(&pixels, color, SHADOW * unit).ok_or(Error::NotDrawn),
        None => Ok(pixels),
    };
    if is_line {
        let mut wing = PathBuilder::new();
        if head > 0.0 {
            wing.move_to(x, 0.0);
            wing.line_to(x - head, -head * WING);
            wing.line_to(x - head, head * WING);
            wing.close();
        }
        if let Some((wing, color)) = wing.finish().zip(shape.edge) {
            pixels.fill_path(&wing, &paint(color), FillRule::Winding, middle, None);
        }
        // the round ends belong to its length
        let (from, to) = (-x + thick / 2.0, if head > 0.0 { x - head * NECK } else { x - thick / 2.0 });
        let mut line = PathBuilder::new();
        line.move_to(from.min(to), 0.0);
        line.line_to(to, 0.0);
        if let Some((line, color)) = line.finish().zip(shape.edge) {
            let line_cap = if head > 0.0 { LineCap::Butt } else { LineCap::Round };
            pixels.stroke_path(&line, &paint(color), &stroke(shape, thick, line_cap), middle, None);
        }
        return finish(pixels);
    }
    let points = corners(shape.figure);
    let thick = if points.is_some() { thick.min(x.min(y) * DEEPEST) } else { thick };
    let radius = round as f32 * x.min(y);
    let outline = |less: f32| match (points, shape.figure) {
        (Some(points), _) => with_corners(points, (x, y), less, round as f32),
        (None, Figure::Circle) => ellipse(x - less, y - less),
        _ if radius > less => rounded(x - less, y - less, radius - less),
        _ => Rect::from_ltrb(less - x, less - y, x - less, y - less).map(PathBuilder::from_rect),
    };
    // where the edge is not closed, or its corners are drawn anew, the inside ends in the middle of it
    let less = if shape.edge.is_some() && (points.is_some() || shape.dash != Dash::Solid) { thick / 2.0 } else { 0.0 };
    if let Some((path, paint)) = outline(less).zip(inside(shape, (x, y))) {
        pixels.fill_path(&path, &paint, FillRule::Winding, middle, None);
    }
    if let Some((path, color)) = outline(thick / 2.0).zip(shape.edge) {
        pixels.stroke_path(&path, &paint(color), &stroke(shape, thick, LineCap::Butt), middle, None);
    }
    finish(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_object_is_as_large_as_it_says() {
        let red = Some(Color([255, 0, 0]));
        let alpha = |pixels: &Pixmap, x: i32, y: i32| {
            let (x, y) = (pixels.width() as i32 / 2 + x, pixels.height() as i32 / 2 + y);
            pixels.pixel(x as u32, y as u32).map_or(0, |pixel| pixel.alpha())
        };
        for figure in [Figure::Rectangle, Figure::Circle, Figure::Line, Figure::Arrow] {
            let shape = Shape { edge: red, wide: 400.0, tall: 200.0, thick: 20.0, ..Shape::new(figure) };
            // half the size in a frame half as large
            for (frame, unit) in [((1080, 1920), 2), ((540, 960), 1)] {
                let pixels = draw_shape(&shape, 0.5, frame).unwrap();
                assert!(alpha(&pixels, 100 * unit - 3, 0) > 200, "{figure:?} reaches its end");
                assert_eq!(alpha(&pixels, 100 * unit + 1, 0), 0, "{figure:?} is not longer");
                if !figure.is_line() {
                    assert!(alpha(&pixels, 0, 50 * unit - 2) > 200 && alpha(&pixels, 0, 50 * unit + 1) == 0);
                    assert_eq!(alpha(&pixels, 100 * unit - 3, 50 * unit - 3), 0, "{figure:?} has round corners");
                }
            }
        }
    }

    #[test]
    fn what_has_corners_fills_its_box_and_nothing_more() {
        let blue = Some(Color([0, 0, 255]));
        for figure in Figure::ALL.into_iter().filter(|figure| corners(*figure).is_some()) {
            for edge in [None, blue] {
                let shape = Shape { edge, wide: 400.0, tall: 300.0, thick: 20.0, ..Shape::new(figure) };
                let pixels = draw_shape(&shape, 0.0, (1080, 1920)).unwrap();
                let (wide, tall) = (pixels.width() as usize, pixels.height() as usize);
                let seen = |i: &usize| pixels.pixels()[*i].alpha() > 127;
                let all: Vec<usize> = (0..wide * tall).filter(seen).collect();
                let reach = |of: fn(usize, usize) -> usize| {
                    let places = all.iter().map(|i| of(*i, wide));
                    places.clone().max().unwrap() + 1 - places.min().unwrap()
                };
                let (x, y) = (reach(|i, wide| i % wide), reach(|i, wide| i / wide));
                // a sharp point is thinner than a pixel at its very end
                assert!((392..=402).contains(&x) && (292..=302).contains(&y), "{figure:?} {edge:?}: {x} x {y}");
            }
        }
    }

    #[test]
    fn a_shadow_leaves_the_object_where_it_is() {
        let plain = Shape { wide: 301.0, tall: 201.0, ..Shape::new(Figure::Rectangle) };
        let shape = Shape { under: Some(Color([0, 0, 0])), ..plain.clone() };
        let (plain, soft) = (draw_shape(&plain, 0.0, (1080, 1920)), draw_shape(&shape, 0.0, (1080, 1920)));
        let (plain, soft) = (plain.unwrap(), soft.unwrap());
        let more = ((soft.width() - plain.width()) / 2, (soft.height() - plain.height()) / 2);
        assert!(more.0 == more.1 && more.0 % 2 == 0 && more.0 > 0);
        let at = |pixels: &Pixmap, x: u32, y: u32| pixels.pixel(x, y).unwrap();
        assert_eq!(at(&soft, more.0 + 5, more.1 + 5), at(&plain, 5, 5));
        let below = at(&soft, soft.width() / 2, more.1 + plain.height() + 8);
        assert!(below.alpha() > 20 && below.red() == 0, "a dark shade lies below");
    }

    #[test]
    fn a_gradient_goes_the_way_it_is_told() {
        let (red, blue) = (Color([255, 0, 0]), Color([0, 0, 255]));
        let shape = Shape { fill: Some(red), fill_to: Some(blue), fill_angle: 90.0, ..Shape::new(Figure::Rectangle) };
        let pixels = draw_shape(&shape, 0.0, (1080, 1920)).unwrap();
        let at = |y: u32| pixels.pixel(pixels.width() / 2, y).unwrap();
        let (top, bottom) = (at(6), at(pixels.height() - 7));
        assert!(top.red() > 240 && top.blue() < 15 && bottom.blue() > 240 && bottom.red() < 15);
    }

    #[test]
    fn dashes_leave_gaps() {
        let line = |dash| Shape { dash, wide: 600.0, thick: 20.0, ..Shape::new(Figure::Line) };
        let full = |dash| {
            let pixels = draw_shape(&line(dash), 0.0, (1080, 1920)).unwrap();
            let y = pixels.height() / 2;
            (0..pixels.width()).filter(|x| pixels.pixel(*x, y).unwrap().alpha() > 127).count()
        };
        let (solid, dashed, dotted) = (full(Dash::Solid), full(Dash::Dashed), full(Dash::Dotted));
        assert!(solid > 595 && dashed < solid * 3 / 4 && dotted < solid * 2 / 3 && dotted > 200);
    }
}
