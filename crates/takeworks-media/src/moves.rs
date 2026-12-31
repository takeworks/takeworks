//! Pictures that move in the frame. Places between two pixels count, so that a slow movement does not tremble.

use crate::Size;

/// Clear pixels around a picture. What lies outside of it is drawn like its outermost pixel.
const ROOM: u32 = 2;
/// How far off a straight line may be from the values it stands for: in pixels, and in parts of what is seen.
const PIXEL: f64 = 0.004;
const PART: f64 = 0.0005;
/// The number of a picture for `perspective`, which counts from 1.
const NUMBER: &str = "(on-1)";
/// Black in a film, from 0 to 1.
const BLACK: f64 = 16.0 / 255.0;

/// Where a picture is in the frame and how it is seen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// Its middle, from 0 at the left to 1 at the right.
    pub x: f64,
    /// The same from the top.
    pub y: f64,
    /// 1 is its own size.
    pub scale: f64,
    /// Degrees, clockwise.
    pub rotation: f64,
    /// From 0 to 1.
    pub opacity: f64,
}

/// Where something stands that never moves and is not turned. It needs no places between two pixels.
pub(crate) fn standing(poses: &[Pose]) -> Option<Pose> {
    poses.first().copied().filter(|first| first.rotation == 0.0 && poses.iter().all(|pose| pose == first))
}

/// These values, one for each picture, as a formula for `ffmpeg`. `count` is its name for the number of a picture.
fn formula(values: &[f64], off: f64, count: &str) -> String {
    // straight pieces: the first picture, the value there, and how much is added with every picture
    let mut pieces: Vec<(usize, f64, f64)> = Vec::new();
    let mut first = 0;
    #[expect(clippy::cast_precision_loss, reason = "a film is not that long")]
    while first < values.len() {
        let start = values[first];
        // the steps that keep every value close enough, narrower with each one
        let (mut least, mut most, mut end) = (f64::NEG_INFINITY, f64::INFINITY, first + 1);
        while let Some(value) = values.get(end) {
            let far = (end - first) as f64;
            let (low, high) = (((value - off - start) / far).max(least), ((value + off - start) / far).min(most));
            if low > high {
                break;
            }
            (least, most, end) = (low, high, end + 1);
        }
        pieces.push((first, start, if end == first + 1 { 0.0 } else { f64::midpoint(least, most) }));
        first = end;
    }
    fn choose(pieces: &[(usize, f64, f64)], count: &str) -> String {
        match pieces {
            [] => "0".to_owned(),
            [(_, start, step)] if step.abs() < 1e-9 => format!("{start:.5}"),
            [(first, start, step)] => format!("{start:.5}+{step:.8}*({count}-{first})"),
            _ => {
                let (before, after) = pieces.split_at(pieces.len() / 2);
                format!("if(lt({count},{}),{},{})", after[0].0, choose(before, count), choose(after, count))
            }
        }
    }
    choose(&pieces, count)
}

/// A part of the frame, in even pixels: its first corner and the one after its last pixel.
type Part = ((u32, u32), (u32, u32));

/// Puts a picture into the frame. `size`: how large the picture is. Only this part of the frame is made. What the
/// picture leaves free has the colour `around`.
fn place(poses: &[Pose], size: Size, frame: Size, (first, last): Part, around: &str) -> String {
    let part = Size { width: last.0 - first.0, height: last.1 - first.1 };
    let (wide, tall) = (size.width.max(part.width) + 2 * ROOM, size.height.max(part.height) + 2 * ROOM);
    // a film keeps colours for two pixels together
    let (wide, tall) = (wide.next_multiple_of(2), tall.next_multiple_of(2));
    let (left, top) = ((wide - size.width) / 4 * 2, (tall - size.height) / 4 * 2);
    let half = |start: u32, side: u32| f64::from(start) + f64::from(side) / 2.0;
    let middle = (half(left, size.width), half(top, size.height));
    // which place of the picture is seen in a corner of the frame
    let corner = |pose: &Pose, (x, y): (f64, f64)| {
        let (sin, cos) = pose.rotation.to_radians().sin_cos();
        let (x, y) = (x + 0.5 + f64::from(first.0), y + 0.5 + f64::from(first.1));
        let from = (x - pose.x * f64::from(frame.width), y - pose.y * f64::from(frame.height));
        let turned = (from.0 * cos + from.1 * sin, from.1 * cos - from.0 * sin);
        (middle.0 - 0.5 + turned.0 / pose.scale, middle.1 - 0.5 + turned.1 / pose.scale)
    };
    let (right, bottom) = (f64::from(wide), f64::from(tall));
    let corners = [(0.0, 0.0), (right, 0.0), (0.0, bottom), (right, bottom)];
    let corners = corners.iter().enumerate().map(|(i, place)| {
        let found: Vec<(f64, f64)> = poses.iter().map(|pose| corner(pose, *place)).collect();
        let x = formula(&found.iter().map(|corner| corner.0).collect::<Vec<_>>(), PIXEL, NUMBER);
        let y = formula(&found.iter().map(|corner| corner.1).collect::<Vec<_>>(), PIXEL, NUMBER);
        format!("x{i}='{x}':y{i}='{y}'")
    });
    format!(
        "pad={wide}:{tall}:{left}:{top}:{around},perspective=eval=frame:interpolation=cubic:{},crop={}:{}:0:0",
        corners.collect::<Vec<_>>().join(":"),
        part.width,
        part.height
    )
}

fn seen(poses: &[Pose]) -> Option<Vec<f64>> {
    poses.iter().any(|pose| pose.opacity < 1.0).then(|| poses.iter().map(|pose| pose.opacity).collect())
}

/// How bright something is, around a value that stays.
fn dim(opacity: &[f64], around: f64) -> String {
    let brightness: Vec<f64> = opacity.iter().map(|part| (around - 0.5) * (1.0 - part)).collect();
    let (contrast, brightness) = (formula(opacity, PART, "n"), formula(&brightness, PART, "n"));
    format!("eq=eval=frame:contrast='{contrast}':brightness='{brightness}'")
}

/// A film that already fills the frame, moved in it. Empty when nothing moves.
pub(crate) fn film(poses: &[Pose], frame: Size) -> String {
    film_of(poses, frame, frame)
}

/// The same for one of another size. Around it everything is black.
pub(crate) fn film_of(poses: &[Pose], size: Size, frame: Size) -> String {
    let still = Pose { x: 0.5, y: 0.5, scale: 1.0, rotation: 0.0, opacity: 1.0 };
    let mut filter = String::new();
    if size != frame || poses.iter().any(|pose| Pose { opacity: 1.0, ..*pose } != still) {
        filter = format!(",{}", place(poses, size, frame, whole(frame), "black"));
    }
    if let Some(opacity) = seen(poses) {
        let colours = formula(&opacity, PART, "n");
        filter += &format!(",{}:saturation='{colours}'", dim(&opacity, BLACK));
    }
    filter
}

/// A picture with clear parts as a film as large as the frame. While it is moved its colours are mixed with how clear
/// they are, so that no edge gets a rim.
/// `input` and `output` are names in the graph, `from` is its first picture in the film. The answer has the place of its
/// corner in the frame.
pub(crate) fn layer(
    poses: &[Pose],
    size: Size,
    frame: Size,
    input: &str,
    output: &str,
    from: u32,
) -> (String, (u32, u32)) {
    let (moved, corner) = picture(poses, size, frame, output, false);
    let count = poses.len();
    let start = format!("[{input}]scale=out_color_matrix=bt709:out_range=tv,format=yuva444p");
    (format!("{start}{moved},trim=end_frame={count},setpts=N+{from}[{output}]"), corner)
}

/// Makes a film without an end of one picture.
pub(crate) const REPEAT: &str = "loop=loop=-1:size=1:start=0,settb=1/30,setpts=N";

/// Moves something with clear parts in the frame and makes a film of it, only as large as the part of the frame it comes
/// to. A picture that stands still is drawn only once. `is_film`: it is a film already. It starts with a comma. The answer
/// has the place of its corner in the frame.
pub(crate) fn picture(poses: &[Pose], size: Size, frame: Size, name: &str, is_film: bool) -> (String, (u32, u32)) {
    let part = poses
        .iter()
        .map(|pose| covered(pose, size, frame))
        .reduce(|a, b| ((a.0.0.min(b.0.0), a.0.1.min(b.0.1)), (a.1.0.max(b.1.0), a.1.1.max(b.1.1))));
    let part = part.unwrap_or_else(|| whole(frame));
    let moved = match poses.first().filter(|first| poses.iter().all(|pose| pose == *first)) {
        Some(pose) => {
            let repeat = if is_film { String::new() } else { format!(",{REPEAT}") };
            format!("{},format=yuva420p{repeat}", clear_part(&[*pose], size, frame, part, name))
        }
        None if is_film => clear_part(poses, size, frame, part, name),
        None => format!(",{REPEAT}{}", clear_part(poses, size, frame, part, name)),
    };
    (moved, part.0)
}

fn whole(frame: Size) -> Part {
    ((0, 0), (frame.width, frame.height))
}

/// The part of the frame that is covered.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "both are within the frame")]
fn covered(pose: &Pose, size: Size, frame: Size) -> Part {
    let (sin, cos) = pose.rotation.to_radians().sin_cos();
    let (wide, tall) = (f64::from(size.width) * pose.scale / 2.0, f64::from(size.height) * pose.scale / 2.0);
    let half = (wide * cos.abs() + tall * sin.abs(), wide * sin.abs() + tall * cos.abs());
    let span = |place: f64, half: f64, side: u32| {
        // the edges are soft, and something that lies outside still needs a picture
        let (middle, half, side) = (place * f64::from(side), half + 4.0, side / 2 * 2);
        let first = (((middle - half) / 2.0).floor() * 2.0).clamp(0.0, f64::from(side - 2)) as u32;
        let last = (((middle + half) / 2.0).ceil() * 2.0).clamp(f64::from(first + 2), f64::from(side)) as u32;
        (first, last)
    };
    let (x, y) = (span(pose.x, half.0, frame.width), span(pose.y, half.1, frame.height));
    ((x.0, y.0), (x.1, y.1))
}

/// Moves a film with clear parts in the frame. `name` is for the names it needs in the graph. It starts with a comma.
pub(crate) fn clear(poses: &[Pose], size: Size, frame: Size, name: &str) -> String {
    clear_part(poses, size, frame, whole(frame), name)
}

fn clear_part(poses: &[Pose], size: Size, frame: Size, part: Part, name: &str) -> String {
    let clear = seen(poses).map_or_else(String::new, |opacity| {
        let dim = dim(&opacity, 0.0);
        format!(",split[{name}a][{name}b];[{name}b]alphaextract,{dim}[{name}c];[{name}a][{name}c]alphamerge")
    });
    let place = place(poses, size, frame, part, "black@0");
    format!("{clear},premultiply=inplace=1,{place},unpremultiply=inplace=1")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_formula_is_as_short_as_the_movement_is_simple() {
        assert_eq!(formula(&[3.0; 500], 0.01, "n"), "3.00000");
        let line: Vec<f64> = (0..500).map(|i| 1.0 + f64::from(i) * 0.25).collect();
        assert!(formula(&line, 0.01, "n").len() < 40);
        let jump = formula(&[0.0, 0.0, 5.0, 5.0], 0.01, "n");
        assert_eq!(jump, "if(lt(n,2),0.00000,5.00000)");
    }
}
