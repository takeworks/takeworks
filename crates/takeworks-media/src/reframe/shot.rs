//! Decides which part of a wide shot to show in another frame.

use super::Size;

/// Space kept around words and drawings.
const MARGIN: f64 = 28.0;

/// A box in the picture: left, top, width, height.
pub(super) type Area = [f64; 4];

/// What was found in the picture at one moment.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Look {
    /// Second of the video.
    pub at: f64,
    /// Faces or lines of text.
    pub found: Vec<Area>,
}

/// The sides of a box: left, top, right, bottom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Sides([f64; 4]);

impl Sides {
    /// With some space around it, but inside the picture.
    fn roomy([left, top, right, bottom]: [f64; 4], wide: Size) -> Self {
        let (width, height) = (f64::from(wide.width), f64::from(wide.height));
        Self([
            (left - MARGIN).max(0.0),
            (top - MARGIN).max(0.0),
            (right + MARGIN).min(width),
            (bottom + MARGIN).min(height),
        ])
    }

    /// The box around two boxes.
    pub fn join(a: Option<Self>, b: Option<Self>) -> Option<Self> {
        let (Some(Self(a)), Some(Self(b))) = (a, b) else { return a.or(b) };
        Some(Self([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]))
    }
}

/// A part to cut out, in whole pixels. Sizes are even, which video needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Crop {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

/// What to do with a shot.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Layout {
    /// Fill the frame with one part, or with two parts above each other.
    Fill(Vec<Crop>),
    /// Show this part whole, with something around it.
    Whole(Crop),
}

/// Cuts off the fraction, then makes it even.
fn even(value: f64) -> i64 {
    (value as i64).div_euclid(2) * 2
}

fn even_rounded(value: f64) -> i64 {
    even(value.round_ties_even())
}

pub(super) fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    match values.len() {
        0 => 0.0,
        n if n % 2 == 1 => values[middle],
        _ => f64::midpoint(values[middle - 1], values[middle]),
    }
}

/// Joins pieces of one line: same height, same row. The reader often splits a title or misses a word
/// in the middle.
fn lines(boxes: &[Area], height: f64) -> Vec<Area> {
    let mut boxes = boxes.to_vec();
    boxes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut lines: Vec<Area> = Vec::new();
    for b in boxes {
        let same_line = lines.iter_mut().find(|a| {
            let (small, large) = (a[3].min(b[3]), a[3].max(b[3]));
            let apart = (a[1] + a[3] / 2.0 - b[1] - b[3] / 2.0).abs();
            small >= height * 0.05 && apart < small * 0.5 && large < small * 1.6
        });
        let Some(a) = same_line else {
            lines.push(b);
            continue;
        };
        let (x, y) = (a[0], a[1].min(b[1]));
        *a = [x, y, (a[0] + a[2]).max(b[0] + b[2]) - x, (a[1] + a[3]).max(b[1] + b[3]) - y];
    }
    lines
}

/// The box around the large lines that stay on screen during a shot.
pub(super) fn big_text(looks: &[&Look], wide: Size) -> Option<Sides> {
    let (width, height) = (f64::from(wide.width), f64::from(wide.height));
    let mut titles: Vec<Vec<Area>> = Vec::new();
    for look in looks {
        for line in lines(&look.found, height) {
            if !(line[3] >= height * 0.05 && line[2] >= width * 0.1 || line[2] >= width * 0.2) {
                continue;
            }
            let same = titles.iter_mut().find(|title| {
                let last = title[title.len() - 1];
                (last[0] - line[0]).abs() < width * 0.06 && (last[1] - line[1]).abs() < height * 0.06
            });
            match same {
                Some(title) => title.push(line),
                None => titles.push(vec![line]),
            }
        }
    }
    // seen in both close reads, so not a misread
    titles.retain(|title| title.len() >= looks.len().min(2));
    let sides = titles.concat().into_iter().map(|b| [b[0], b[1], b[0] + b[2], b[1] + b[3]]);
    let all = sides.reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])?;
    Some(Sides::roomy(all, wide))
}

/// A small colour picture of a moment.
#[derive(Debug, Clone, Copy)]
pub(super) struct Thumbnail<'a> {
    /// Three bytes for every pixel, row by row.
    pub pixels: &'a [[u8; 3]],
    /// Pixels in a row.
    pub width: usize,
}

impl Thumbnail<'_> {
    fn middle_color(&self) -> [f64; 3] {
        [0, 1, 2].map(|channel| median(self.pixels.iter().map(|p| f64::from(p[channel])).collect()))
    }
}

/// Where the drawing is in a shot with an even background, such as a diagram.
pub(super) fn drawing(shot: &[Thumbnail], wide: Size) -> Option<Sides> {
    let first = shot.first()?;
    let (width, height) = (first.width, first.pixels.len() / first.width);
    let mut seen = vec![false; width * height];
    let mut background = Vec::new();
    for picture in shot {
        let middle = picture.middle_color();
        let stands_out: Vec<bool> = picture
            .pixels
            .iter()
            .map(|pixel| pixel.iter().zip(middle).any(|(value, middle)| (f64::from(*value) - middle).abs() > 30.0))
            .collect();
        let count = stands_out.iter().filter(|out| **out).count();
        background.push(1.0 - count as f64 / stands_out.len() as f64);
        for column in 0..width {
            // one or two pixels in a column are noise
            let rows = (column..stands_out.len()).step_by(width).filter(|i| stands_out[*i]);
            if rows.clone().count() >= 3 {
                rows.for_each(|i| seen[i] = true);
            }
        }
    }
    if median(background) < 0.6 {
        return None; // a filmed scene: its middle is the best guess
    }
    let colors: Vec<_> = shot.iter().map(Thumbnail::middle_color).collect();
    let middle = [0, 1, 2].map(|channel| median(colors.iter().map(|color| color[channel]).collect()));
    // a near-black surround is letterboxing or a split-screen border, not a drawing on a canvas
    if middle.iter().all(|&channel| channel < 20.0) {
        return None;
    }
    let places = || seen.iter().enumerate().filter(|(_, seen)| **seen).map(|(i, _)| i);
    let (left, right) = (places().map(|i| i % width).min()?, places().map(|i| i % width).max()?);
    let (top, bottom) = (places().next()? / width, places().next_back()? / width);
    if left == 0 && right == width - 1 {
        return None; // from edge to edge: a dark scene, not a drawing on a background
    }
    let (across, down) = (f64::from(wide.width) / width as f64, f64::from(wide.height) / height as f64);
    let sides = [left as f64 * across, top as f64 * down, (right + 1) as f64 * across, (bottom + 1) as f64 * down];
    Some(Sides::roomy(sides, wide))
}

/// The color behind a drawing, for `ffmpeg`.
pub(super) fn background(shot: &[Thumbnail]) -> String {
    let colors: Vec<_> = shot.iter().map(Thumbnail::middle_color).collect();
    let middle = [0, 1, 2].map(|channel| median(colors.iter().map(|color| color[channel]).collect()) as u8);
    format!("0x{:02X}{:02X}{:02X}", middle[0], middle[1], middle[2])
}

/// Up to two moments of a shot worth reading carefully: where the quick look saw the most text.
pub(super) fn worth_reading((start, end): (f64, f64), quick: &[Look]) -> Vec<f64> {
    let area = |look: &Look| look.found.iter().map(|b| b[2] * b[3]).sum::<f64>();
    let inside = quick.iter().filter(|q| start + 0.05 <= q.at && q.at < end - 0.03 && !q.found.is_empty());
    let mut best: Vec<(f64, f64)> = inside.map(|look| (area(look), look.at)).collect();
    best.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.total_cmp(&a.1)));
    let Some((_, first)) = best.first().copied() else { return Vec::new() };
    let second = best.get(1).map(|(_, at)| *at).unwrap_or_else(|| {
        let later = if first + 0.25 < end { 0.2 } else { -0.2 };
        let at = (first + later).max(start + 0.06).min(end - 0.05);
        (at * 1000.0).round_ties_even() / 1000.0
    });
    let mut both = vec![first, second];
    both.sort_by(f64::total_cmp);
    both.dedup();
    both
}

/// A crop with this shape around a face: the face is in the middle, and slightly above it vertically.
/// `share`: how much of the height the face takes.
fn around_face([x, y, width, height]: Area, shape: f64, wide: Size, share: f64) -> Crop {
    let (all_width, all_height) = (f64::from(wide.width), f64::from(wide.height));
    let mut crop_height = all_height.min((height / share).max(all_height / 1.9));
    let mut crop_width = crop_height * shape;
    if crop_width > all_width {
        crop_width = all_width;
        crop_height = crop_width / shape;
    }
    Crop {
        x: even_rounded((x + width / 2.0 - crop_width / 2.0).min(all_width - crop_width).max(0.0)),
        y: even_rounded((y + height / 2.0 - crop_height * 0.4).min(all_height - crop_height).max(0.0)),
        width: even(crop_width),
        height: even(crop_height),
    }
}

/// One crop around the faces of a shot, or two when two people sit far apart.
pub(super) fn people(faces: &[&Look], shape: f64, wide: Size) -> Vec<Crop> {
    let (width, height) = (f64::from(wide.width), f64::from(wide.height));
    let mut people: Vec<Vec<Area>> = Vec::new();
    for face in faces.iter().flat_map(|look| &look.found) {
        let same = people.iter_mut().find(|person| {
            let last = person[person.len() - 1];
            (last[0] + last[2] / 2.0 - face[0] - face[2] / 2.0).abs() < face[2].max(last[2]) * 1.1
        });
        match same {
            Some(person) => person.push(*face),
            None => people.push(vec![*face]),
        }
    }
    let often = (faces.len() as f64 * 0.4).max(1.0);
    let mut people: Vec<Area> = people
        .iter()
        .filter(|person| person.len() as f64 >= often)
        .map(|person| [0, 1, 2, 3].map(|side| median(person.iter().map(|face| face[side]).collect())))
        .collect();
    people.sort_by(|a, b| b[2].total_cmp(&a[2]));
    let Some(largest) = people.first().map(|face| face[2]) else {
        let crop = width.min(height * shape);
        let x = even((width - crop) / 2.0);
        return vec![Crop { x, y: 0, width: even(crop), height: even(crop / shape) }];
    };
    people.truncate(2);
    people.retain(|face| face[2] > largest * 0.55);
    people.sort_by(|a, b| a[0].total_cmp(&b[0]));
    if let [a, b] = people[..] {
        let together = b[0] + b[2] - a[0];
        if together > height * shape * 0.68 {
            return people.iter().map(|face| around_face(*face, shape * 2.0, wide, 0.3)).collect();
        }
        let both = [a[0], a[1].min(b[1]), together, a[3].max(b[3])];
        return vec![around_face(both, shape, wide, 0.16)];
    }
    vec![around_face(people[0], shape, wide, if shape < 1.0 { 0.24 } else { 0.3 })]
}

/// A place on the way of the crop: second of the shot, and its left side.
pub(super) type Turn = (f64, f64);

/// The way of the crop when one person moves too far for a frame that stands still. Empty: it can stand still.
pub(super) fn follow(looks: &[&Look], crop: Crop, start: f64, wide: Size) -> Vec<Turn> {
    let (width, most) = (crop.width as f64, wide.width as f64 - crop.width as f64);
    let middle = |face: &Area| face[0] + face[2] / 2.0;
    let mut last = crop.x as f64 + width / 2.0;
    let (mut seen, mut in_company): (Vec<Turn>, usize) = (Vec::new(), 0);
    for look in looks {
        let largest = look.found.iter().map(|face| face[2]).fold(0.0, f64::max);
        let large = || look.found.iter().filter(|face| face[2] > largest * 0.55);
        in_company += usize::from(large().count() > 1);
        let Some(face) = large().min_by(|a, b| (middle(a) - last).abs().total_cmp(&(middle(b) - last).abs())) else {
            continue;
        };
        last = middle(face);
        seen.push(((look.at - start).max(0.0), (last - width / 2.0).clamp(0.0, most.max(0.0))));
    }
    let stays = seen.iter().all(|(_, x)| (x - crop.x as f64).abs() <= width * 0.18);
    if seen.len() < 3 || stays || in_company * 5 > looks.len() * 2 {
        return Vec::new();
    }
    // a face read wrong once is not a movement, and a camera does not shake
    let steady: Vec<Turn> = (0..seen.len())
        .map(|i| {
            let near = &seen[i.saturating_sub(1)..(i + 2).min(seen.len())];
            (seen[i].0, median(near.iter().map(|(_, x)| *x).collect()))
        })
        .collect();
    let smooth: Vec<Turn> = steady
        .iter()
        .map(|&(at, _)| {
            let near: Vec<f64> =
                steady.iter().filter(|(other, _)| (other - at).abs() <= 0.6).map(|(_, x)| *x).collect();
            (at, near.iter().sum::<f64>() / near.len() as f64)
        })
        .collect();
    turns(&smooth, width * 0.025)
}

/// Only the points where the way turns. What is left out lies within `reach` of the straight line.
fn turns(way: &[Turn], reach: f64) -> Vec<Turn> {
    let [first, .., last] = way else { return way.to_vec() };
    let off = |(at, x): Turn| {
        let part = (at - first.0) / (last.0 - first.0).max(0.001);
        (x - first.1 - (last.1 - first.1) * part).abs()
    };
    let farthest = (1..way.len() - 1).max_by(|a, b| off(way[*a]).total_cmp(&off(way[*b])));
    let Some(farthest) = farthest.filter(|i| off(way[*i]) > reach) else { return vec![*first, *last] };
    let mut kept = turns(&way[..=farthest], reach);
    kept.pop();
    kept.extend(turns(&way[farthest..], reach));
    kept
}

/// The `ffmpeg` filter of a shot whose crop moves. It is cut out after scaling, so that the steps are smaller.
pub(super) fn moving(i: usize, trim: &str, crop: Crop, path: &[Turn], frame: Size) -> String {
    let (w, h) = (frame.width, frame.height);
    let scale = f64::from(w) / crop.width as f64;
    let mut place = format!("{:.1}", path[0].1 * scale);
    let mut speed = 0.0;
    for (from, to) in path.iter().zip(&path[1..]) {
        let next = (to.1 - from.1) * scale / (to.0 - from.0).max(0.001);
        // written as changes of speed: parts inside each other would become too deep in a long shot
        place += &format!("{:+.2}*max(t-{:.3},0)", next - speed, from.0);
        speed = next;
    }
    if let Some((end, _)) = path.last() {
        place += &format!("{:+.2}*max(t-{end:.3},0)", -speed);
    }
    let y = (crop.y as f64 * scale).round();
    format!("[s{i}]{trim},scale=iw*{scale:.5}:ih*{scale:.5}:flags=lanczos,crop={w}:{h}:'{place}':{y},setsar=1[k{i}]")
}

/// Changes the crops of a shot so that large text or a drawing in it stays whole.
pub(super) fn layout(crops: Vec<Crop>, faces: &[&Look], keep: Option<Sides>, shape: f64, wide: Size) -> Layout {
    let (Some(Sides([left, top, right, bottom])), [crop]) = (keep, &crops[..]) else { return Layout::Fill(crops) };
    let (width, height) = (f64::from(wide.width), f64::from(wide.height));
    let (x, y, w, h) = (crop.x as f64, crop.y as f64, crop.width as f64, crop.height as f64);
    if x <= left && right <= x + w && y <= top && bottom <= y + h {
        return Layout::Fill(crops);
    }
    let firsts: Vec<f64> = faces.iter().filter_map(|look| look.found.first()).map(|face| face[2]).collect();
    let has_face = !firsts.is_empty();
    if has_face && median(firsts) > width * 0.1 && bottom - top < height * 0.16 {
        return Layout::Fill(crops); // someone is talking to camera: a name tag matters less than the face
    }
    let slice = width.min(height * shape);
    if right - left <= slice && !has_face {
        let x = even(((left + right - slice) / 2.0).min(width - slice).max(0.0));
        return Layout::Fill(vec![Crop { x, y: 0, width: even(slice), height: even(slice / shape) }]);
    }
    let shown = width.min((right - left).max(width * 0.62));
    let x = even(((left + right - shown) / 2.0).min(width - shown).max(0.0));
    Layout::Whole(Crop { x, y: 0, width: even(shown), height: i64::from(wide.height) })
}

/// Pixels at or below this RGB level count as black borders or boxes.
const BLACK_LEVEL: u8 = 18;
/// Share of black pixels in a row or column that marks it as a border or divider.
const BLACK_LINE_SHARE: f64 = 0.88;
/// Share of black pixels inside a crop that proves a black box leaked into it.
const BLACK_CROP_SHARE: f64 = 0.12;
/// Smallest non-black content side worth cropping into, in thumbnail pixels.
const MIN_CONTENT_SIDE: usize = 16;

fn is_black(pixel: [u8; 3]) -> bool {
    pixel[0] <= BLACK_LEVEL && pixel[1] <= BLACK_LEVEL && pixel[2] <= BLACK_LEVEL
}

/// Share of near-black pixels in a thumbnail rectangle `[x0..x1, y0..y1]`.
fn black_share(shot: &[Thumbnail], (x0, y0, x1, y1): (usize, usize, usize, usize)) -> f64 {
    if shot.is_empty() || x1 <= x0 || y1 <= y0 {
        return 0.0;
    }
    let mut shares = Vec::with_capacity(shot.len());
    let total = ((x1 - x0) * (y1 - y0)) as f64;
    for pic in shot {
        let mut black = 0usize;
        for y in y0..y1 {
            let row = &pic.pixels[y * pic.width..];
            black += row[x0..x1].iter().filter(|&&p| is_black(p)).count();
        }
        shares.push(black as f64 / total);
    }
    median(shares)
}

/// Tight non-black rectangle `(x0, y0, x1, y1)` in thumbnail pixels inside a search region.
fn active_rect(
    shot: &[Thumbnail],
    (rx0, ry0, rx1, ry1): (usize, usize, usize, usize),
) -> Option<(usize, usize, usize, usize)> {
    if shot.is_empty() || rx1 <= rx0 || ry1 <= ry0 {
        return None;
    }
    let row_is_black = |y: usize| black_share(shot, (rx0, y, rx1, y + 1)) >= BLACK_LINE_SHARE;
    let mut y0 = ry0;
    while y0 < ry1 && row_is_black(y0) {
        y0 += 1;
    }
    let mut y1 = ry1;
    while y1 > y0 && row_is_black(y1 - 1) {
        y1 -= 1;
    }
    if y1.saturating_sub(y0) < MIN_CONTENT_SIDE {
        return None;
    }
    let col_is_black = |x: usize| black_share(shot, (x, y0, x + 1, y1)) >= BLACK_LINE_SHARE;
    let mut x0 = rx0;
    while x0 < rx1 && col_is_black(x0) {
        x0 += 1;
    }
    let mut x1 = rx1;
    while x1 > x0 && col_is_black(x1 - 1) {
        x1 -= 1;
    }
    if x1.saturating_sub(x0) < MIN_CONTENT_SIDE {
        return None;
    }
    Some((x0, y0, x1, y1))
}

/// Finds a vertical divider column splitting a wide frame into left and right panels.
fn vertical_divider(shot: &[Thumbnail], (x0, y0, x1, y1): (usize, usize, usize, usize)) -> Option<(usize, usize)> {
    let width = x1.saturating_sub(x0);
    if width < MIN_CONTENT_SIDE * 2 {
        return None;
    }
    let lo = x0 + width * 30 / 100;
    let hi = x0 + width * 70 / 100;
    let mut run_start = None;
    let mut best: Option<(usize, usize)> = None;
    for x in lo..hi {
        if black_share(shot, (x, y0, x + 1, y1)) >= BLACK_LINE_SHARE {
            let start = *run_start.get_or_insert(x);
            if best.is_none_or(|(a, b)| x + 1 - start > b - a) {
                best = Some((start, x + 1));
            }
        } else {
            run_start = None;
        }
    }
    best.filter(|&(a, b)| a > x0 + MIN_CONTENT_SIDE && x1 > b + MIN_CONTENT_SIDE)
}

/// Converts a thumbnail rectangle into wide-frame pixel coordinates.
fn to_wide((x0, y0, x1, y1): (usize, usize, usize, usize), thumb: (usize, usize), wide: Size) -> Sides {
    let (sx, sy) = (f64::from(wide.width) / thumb.0 as f64, f64::from(wide.height) / thumb.1 as f64);
    Sides([x0 as f64 * sx, y0 as f64 * sy, x1 as f64 * sx, y1 as f64 * sy])
}

/// Converts a wide-frame crop into thumbnail coordinates.
fn crop_to_thumb(crop: Crop, thumb: (usize, usize), wide: Size) -> (usize, usize, usize, usize) {
    let (sx, sy) = (thumb.0 as f64 / f64::from(wide.width), thumb.1 as f64 / f64::from(wide.height));
    let x0 = ((crop.x as f64 * sx).floor().max(0.0) as usize).min(thumb.0);
    let y0 = ((crop.y as f64 * sy).floor().max(0.0) as usize).min(thumb.1);
    let x1 = (((crop.x + crop.width) as f64 * sx).ceil().max(0.0) as usize).min(thumb.0);
    let y1 = (((crop.y + crop.height) as f64 * sy).ceil().max(0.0) as usize).min(thumb.1);
    (x0, y0, x1, y1)
}

/// Fits a crop of aspect `shape` strictly inside `bounds`, centered near `(cx, cy)`.
fn crop_inside(Sides([left, top, right, bottom]): Sides, shape: f64, center: (f64, f64)) -> Option<Crop> {
    let (bw, bh) = (right - left, bottom - top);
    if bw < 64.0 || bh < 64.0 {
        return None;
    }
    let (mut w, mut h) = (bh * shape, bh);
    if w > bw {
        w = bw;
        h = w / shape;
    }
    let (w, h) = (even(w), even(h));
    if w < 64 || h < 64 {
        return None;
    }
    let (wf, hf) = (w as f64, h as f64);
    let x = even_rounded((center.0 - wf / 2.0).clamp(left, (right - wf).max(left)));
    let y = even_rounded((center.1 - hf * 0.42).clamp(top, (bottom - hf).max(top)));
    Some(Crop { x, y, width: w, height: h })
}

/// Median boxes of the faces present in a shot, largest first.
fn stable_faces(faces: &[&Look]) -> Vec<Area> {
    let mut grouped: Vec<Vec<Area>> = Vec::new();
    for face in faces.iter().flat_map(|look| &look.found) {
        let same = grouped.iter_mut().find(|person| {
            let last = person[person.len() - 1];
            (last[0] + last[2] / 2.0 - face[0] - face[2] / 2.0).abs() < face[2].max(last[2]) * 1.1
        });
        match same {
            Some(person) => person.push(*face),
            None => grouped.push(vec![*face]),
        }
    }
    let often = (faces.len() as f64 * 0.4).max(1.0);
    let mut people: Vec<Area> = grouped
        .iter()
        .filter(|person| person.len() as f64 >= often)
        .map(|person| [0, 1, 2, 3].map(|side| median(person.iter().map(|face| face[side]).collect())))
        .collect();
    people.sort_by(|a, b| (b[2] * b[3]).total_cmp(&(a[2] * a[3])));
    people
}

/// Removes black boxes from letterboxed or split-screen shots. For split-screen shots that would
/// otherwise stack two crops with black bars (and push captions to the middle), crops cleanly into
/// the single primary active panel so captions stay at the bottom.
pub(super) fn avoid_split_black(layout: Layout, faces: &[&Look], shot: &[Thumbnail], shape: f64, wide: Size) -> Layout {
    let Some(first) = shot.first() else { return layout };
    let (tw, th) = (first.width, first.pixels.len() / first.width);
    if tw == 0 || th == 0 {
        return layout;
    }
    let Some(active) = active_rect(shot, (0, 0, tw, th)) else { return layout };
    let has_letterbox = active.1 >= th * 8 / 100 || th - active.3 >= th * 8 / 100;
    let has_pillarbox = active.0 >= tw * 6 / 100 || tw - active.2 >= tw * 6 / 100;
    let divider = vertical_divider(shot, active);

    match layout {
        Layout::Fill(ref crops) if crops.len() == 2 => {
            let crops_have_black = crops.iter().any(|&crop| {
                let rect = crop_to_thumb(crop, (tw, th), wide);
                black_share(shot, rect) >= BLACK_CROP_SHARE
            });
            if !has_letterbox && divider.is_none() && !crops_have_black {
                return layout;
            }
            let (mid_left, mid_right) = divider.unwrap_or_else(|| {
                let mid = (active.0 + active.2) / 2;
                (mid, mid)
            });
            let left_rect = active_rect(shot, (active.0, active.1, mid_left, active.3));
            let right_rect = active_rect(shot, (mid_right, active.1, active.2, active.3));
            let panels: Vec<Sides> =
                [left_rect, right_rect].into_iter().flatten().map(|rect| to_wide(rect, (tw, th), wide)).collect();
            let people = stable_faces(faces);
            let chosen = if let Some(primary) = people.first() {
                let center = (primary[0] + primary[2] / 2.0, primary[1] + primary[3] / 2.0);
                let panel = panels
                    .iter()
                    .copied()
                    .find(|Sides([l, t, r, b])| center.0 >= *l && center.0 <= *r && center.1 >= *t && center.1 <= *b)
                    .unwrap_or_else(|| to_wide(active, (tw, th), wide));
                crop_inside(panel, shape, center)
            } else {
                let panel = panels
                    .into_iter()
                    .max_by(|Sides(a), Sides(b)| {
                        ((a[2] - a[0]) * (a[3] - a[1])).total_cmp(&((b[2] - b[0]) * (b[3] - b[1])))
                    })
                    .unwrap_or_else(|| to_wide(active, (tw, th), wide));
                crop_inside(panel, shape, ((panel.0[0] + panel.0[2]) / 2.0, (panel.0[1] + panel.0[3]) / 2.0))
            };
            chosen.map_or(layout, |crop| Layout::Fill(vec![crop]))
        }
        Layout::Fill(ref crops) if crops.len() == 1 && (has_letterbox || has_pillarbox || divider.is_some()) => {
            let crop = crops[0];
            let bounds = if let Some((mid_left, mid_right)) = divider {
                let center_x = crop.x as f64 + crop.width as f64 / 2.0;
                let left_rect = active_rect(shot, (active.0, active.1, mid_left, active.3));
                let right_rect = active_rect(shot, (mid_right, active.1, active.2, active.3));
                let pick = if center_x < f64::from(wide.width) / 2.0 {
                    left_rect.or(right_rect)
                } else {
                    right_rect.or(left_rect)
                };
                to_wide(pick.unwrap_or(active), (tw, th), wide)
            } else {
                to_wide(active, (tw, th), wide)
            };
            let Sides([l, t, r, b]) = bounds;
            let fits_already = crop.x as f64 >= l
                && (crop.x + crop.width) as f64 <= r
                && crop.y as f64 >= t
                && (crop.y + crop.height) as f64 <= b;
            if fits_already {
                return layout;
            }
            let center = (crop.x as f64 + crop.width as f64 / 2.0, crop.y as f64 + crop.height as f64 * 0.42);
            crop_inside(bounds, shape, center).map_or(layout, |clean| Layout::Fill(vec![clean]))
        }
        _ => layout,
    }
}

/// The `ffmpeg` filters that take shot `i` from `[s{i}]` to `[k{i}]` in the size of `frame`.
/// `color`: what is around a drawing, instead of a blurred copy.
pub(super) fn filters(i: usize, trim: &str, layout: &Layout, frame: Size, color: Option<&str>) -> Vec<String> {
    let (w, h) = (i64::from(frame.width), i64::from(frame.height));
    let Crop { x, y, width, height } = match layout {
        Layout::Whole(part) => return whole(i, trim, *part, frame, color),
        Layout::Fill(crops) if crops.len() == 1 => crops[0],
        Layout::Fill(crops) => {
            let mut all = vec![format!("[s{i}]{trim},split=2[a{i}][b{i}]")];
            all.extend(["a", "b"].iter().zip(crops).map(|(name, crop)| {
                let Crop { x, y, width, height } = crop;
                let half = h / 2;
                format!(
                    "[{name}{i}]crop={width}:{height}:{x}:{y},scale={w}:{half}:flags=lanczos,setsar=1[{name}{name}{i}]"
                )
            }));
            let line = h / 2 - 3;
            all.push(format!("[aa{i}][bb{i}]vstack,drawbox=y={line}:h=6:color=0x141312:t=fill[k{i}]"));
            return all;
        }
    };
    vec![format!("[s{i}]{trim},crop={width}:{height}:{x}:{y},scale={w}:{h}:flags=lanczos,setsar=1[k{i}]")]
}

/// The picture sits above the middle, between the title and the captions.
fn whole(i: usize, trim: &str, part: Crop, frame: Size, color: Option<&str>) -> Vec<String> {
    let Crop { x, y, width, height } = part;
    let (w, h) = (f64::from(frame.width), f64::from(frame.height));
    let scale = (w / width as f64).min(h / height as f64);
    let (shown_width, shown_height) = (even_rounded(width as f64 * scale), even_rounded(height as f64 * scale));
    let (w, h) = (i64::from(frame.width), i64::from(frame.height));
    let top = if h as f64 > w as f64 * 1.2 {
        (h as f64 * 0.43 - shown_height as f64 / 2.0).min((h - shown_height) as f64).max(0.0).round_ties_even() as i64
    } else {
        (h - shown_height) / 2
    };
    let left = (w - shown_width) / 2;
    let cut = format!("crop={width}:{height}:{x}:{y},scale={shown_width}:{shown_height}:flags=lanczos");
    if let Some(color) = color {
        return vec![format!(
            "[s{i}]{trim},{cut},pad={w}:{h}:{left}:{top}:color={color},setsar=1,format=yuv420p[k{i}]"
        )];
    }
    let shape = w as f64 / h as f64;
    let behind_width = width.min((height as f64 * shape) as i64);
    let behind_height = height.min((behind_width as f64 / shape) as i64);
    let (behind_x, behind_y) = (x + (width - behind_width) / 2, y + (height - behind_height) / 2);
    let (behind_width, behind_height) = (behind_width / 2 * 2, behind_height / 2 * 2);
    let (small_width, small_height) = ((w / 8).max(2) / 2 * 2, (h / 8).max(2) / 2 * 2);
    vec![
        format!("[s{i}]{trim},split=2[f{i}][g{i}]"),
        format!(
            "[g{i}]crop={behind_width}:{behind_height}:{behind_x}:{behind_y},scale={small_width}:{small_height},\
             gblur=sigma=16,scale={w}:{h}:flags=bicubic,eq=brightness=-0.12:saturation=0.85[h{i}]"
        ),
        format!("[f{i}]{cut}[j{i}]"),
        format!("[h{i}][j{i}]overlay={left}:{top},setsar=1,format=yuv420p[k{i}]"),
    ]
}
