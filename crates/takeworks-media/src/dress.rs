//! What is done to a picture itself before it lies in the frame, and what lies behind it.

use std::fmt::Write;

use crate::{
    LayerPicture, Size,
    film::timed,
    moves,
    moves::Pose,
    redact::{BlurBox, face_blur_filter},
};

/// How much larger than the frame the blurred picture is, so that its soft edges are not seen.
const LARGER: f64 = 1.25;
/// How far the blur reaches, as a part of the shorter side of the frame. The window does the same, see `screen.ts`.
const BLUR: f64 = 0.04;
/// The blurred picture is drawn this many times smaller. Nobody can see that.
const SMALLER: u32 = 4;

/// What is seen where a picture does not reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    /// Red, green and blue.
    Color([u8; 3]),
    /// The picture itself, large and blurred.
    Blur,
}

/// What is done to the picture of a shot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dress {
    /// The size of the file.
    pub size: Size,
    /// What is cut off on the left, at the top, on the right and at the bottom, as parts of the picture.
    pub crop: [f64; 4],
    /// Whether left and right change places, and up and down.
    pub mirror: (bool, bool),
    /// How round its corners are, from 0 to 1.
    pub round: f64,
    /// What lies behind it.
    pub behind: Backdrop,
    /// Whether it is always so large that it covers the frame, though all of it is there. Then it is drawn from as
    /// many pixels as it has, because small words in it are read.
    pub covers: bool,
    /// How much of the old red, green and blue is in the new ones, and what is added. No factor may reach 4.
    pub colours: Option<[[f64; 4]; 3]>,
}

impl Default for Dress {
    fn default() -> Self {
        Self {
            size: Size { width: 0, height: 0 },
            crop: [0.0; 4],
            mirror: (false, false),
            round: 0.0,
            behind: Backdrop::Color([0; 3]),
            covers: false,
            colours: None,
        }
    }
}

/// The nearest even number of pixels, and never none.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a side is a small number above 0")]
fn even(side: f64) -> u32 {
    ((side / 2.0).round() as u32 * 2).max(2)
}

/// What makes a picture stand still at its place, and where its corner is then. `None`: it moves, or is larger than its
/// own size.
fn stand(poses: &[Pose], size: Size, frame: Size) -> Option<(String, (f64, f64))> {
    let middle = Pose { x: 0.5, y: 0.5, scale: 1.0, rotation: 0.0, opacity: 1.0 };
    let pose = if poses.is_empty() { Some(middle) } else { moves::standing(poses) };
    let pose = pose.filter(|pose| pose.scale <= 1.0)?;
    // an even pixel, because a film keeps colours for two pixels together
    let start =
        |place: f64, frame: u32, side: u32| ((place * f64::from(frame) - f64::from(side) / 2.0) / 2.0).round() * 2.0;
    let clear = if pose.opacity < 1.0 { format!(",lutyuv=a=val*{:.4}", pose.opacity) } else { String::new() };
    Some((clear, (start(pose.x, frame.width, size.width), start(pose.y, frame.height, size.height))))
}

impl Dress {
    /// Whether it has to lie over something. Otherwise black around it does.
    pub(crate) fn is_laid(&self, fills: bool, poses: &[Pose]) -> bool {
        let stands = moves::standing(poses).is_some_and(|pose| pose.scale <= 1.0);
        stands || self.round > 0.0 || self.behind != Self::default().behind && (!fills || !poses.is_empty())
    }

    /// Cuts and turns the picture of the file. It ends with a comma, when there is anything to do.
    pub(crate) fn cut(&self) -> String {
        let mut filter = String::new();
        if self.crop != [0.0; 4] {
            let [left, top, right, bottom] = self.crop;
            let (width, height) = (1.0 - left - right, 1.0 - top - bottom);
            let _ = write!(
                filter,
                "crop=2*round(iw*{width:.6}/2):2*round(ih*{height:.6}/2):2*round(iw*{left:.6}/2):2*round(ih*{top:.6}/2),"
            );
        }
        filter += if self.mirror.0 { "hflip," } else { "" };
        filter += if self.mirror.1 { "vflip," } else { "" };
        filter
    }

    /// Changes the colours. It starts with a comma, when there is anything to do.
    pub(crate) fn tint(&self) -> String {
        let Some(colours) = &self.colours else { return String::new() };
        // Nothing is seen through the picture, so its fourth part is 1 and carries what is added.
        // One factor may only go to 2, so the rest comes in a second step. Whatever gets too bright there is white anyway
        let mix = colours.iter().zip(["r", "g", "b"]).flat_map(|(row, to)| {
            row.iter().zip(["r", "g", "b", "a"]).map(move |(part, from)| format!("{to}{from}={:.6}", part / 2.0))
        });
        let mix = mix.collect::<Vec<_>>().join(":");
        format!(
            ",scale=in_color_matrix=bt709:in_range=tv,format=gbrap16le,colorchannelmixer={mix},colorchannelmixer=rr=2:gg=2:bb=2,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p"
        )
    }

    /// How large the picture is in the frame.
    pub(crate) fn seen(&self, fills: bool, poses: &[Pose], frame: Size) -> Size {
        let own = self.own(fills, frame);
        // one that stands there gets its size at once. That is quick, and sharper
        let scale = moves::standing(poses).map(|pose| pose.scale).filter(|scale| *scale <= 1.0).unwrap_or(1.0);
        Size { width: even(f64::from(own.width) * scale), height: even(f64::from(own.height) * scale) }
    }

    /// The same for one that covers the frame: a larger picture, and poses that make it look the same.
    pub(crate) fn sharp(&self, fills: bool, poses: &[Pose], frame: Size) -> Option<(Size, Vec<Pose>)> {
        if fills || !self.covers || poses.is_empty() || moves::standing(poses).is_some_and(|pose| pose.scale <= 1.0) {
            return None;
        }
        let (own, [left, top, right, bottom]) = (self.own(fills, frame), self.crop);
        let parts = |all: u32, cut: f64, own: u32, frame: u32| {
            let (all, own) = (f64::from(all) * (1.0 - cut), f64::from(own));
            (all / own, f64::from(frame) / own)
        };
        let wide = parts(self.size.width, left + right, own.width, frame.width);
        let tall = parts(self.size.height, top + bottom, own.height, frame.height);
        // never larger than it is shown, so nothing is left out between two pixels
        let by = wide.0.min(tall.0).min(wide.1.max(tall.1));
        if by <= 1.0 {
            return None;
        }
        let size = Size { width: even(f64::from(own.width) * by), height: even(f64::from(own.height) * by) };
        let by = (f64::from(size.width) / f64::from(own.width)).min(f64::from(size.height) / f64::from(own.height));
        Some((size, poses.iter().map(|pose| Pose { scale: pose.scale / by, ..*pose }).collect()))
    }

    /// How large it is before it is moved.
    fn own(&self, fills: bool, frame: Size) -> Size {
        let Size { width, height } = self.size;
        if fills || width == 0 || height == 0 {
            return frame;
        }
        let [left, top, right, bottom] = self.crop;
        let (width, height) = (f64::from(width) * (1.0 - left - right), f64::from(height) * (1.0 - top - bottom));
        let by = (f64::from(frame.width) / width).min(f64::from(frame.height) / height);
        Size { width: even(width * by).min(frame.width), height: even(height * by).min(frame.height) }
    }

    /// A picture that is white where one with round corners is seen. `is_film`: for as long as it is needed.
    fn corners(&self, size: Size, is_film: bool) -> String {
        let (half, radius) = (
            (f64::from(size.width) / 2.0, f64::from(size.height) / 2.0),
            f64::from(size.width.min(size.height)) / 2.0 * self.round,
        );
        // how far a pixel is from the middle of its corner
        let far = |place: &str, half: f64| format!("max(abs({place}+0.5-{half})-{:.3},0)", half - radius);
        format!(
            "color=black:s={}x{}:r=30,format=gray,trim=end_frame=1,geq=lum='255*clip({radius:.3}+0.5-hypot({},{}),0,1)'{}",
            size.width,
            size.height,
            far("X", half.0),
            far("Y", half.1),
            if is_film { ",loop=loop=-1:size=1:start=0,settb=1/30,setpts=N" } else { "" }
        )
    }

    /// A photo or a clip as a film with clear parts, to lie over another one. The answer has the place of its corner in the frame.
    /// `count`: how many pictures. `from`: its first one in the film. `input` and `name` are names in the graph.
    pub(crate) fn over(
        &self,
        &LayerPicture { first, speed, fills, is_clear, .. }: &LayerPicture,
        (poses, count): (&[Pose], u32),
        frame: Size,
        (input, name): (&str, &str),
        from: u32,
        blurs: &[BlurBox],
    ) -> (String, (f64, f64)) {
        let size = self.seen(fills, poses, frame);
        let Size { width, height } = size;
        let shape = if fills { format!("increase,crop={width}:{height}") } else { "disable".to_owned() };
        // what is seen at an edge is not mixed with the colour of what is clear next to it
        let (mixed, back) = if is_clear {
            ("format=gbrap,premultiply=inplace=1,", ",format=gbrap,unpremultiply=inplace=1")
        } else {
            ("", "")
        };
        // a clip that is a picture short holds its last one
        let (timed, held) = match first {
            Some(first) => (timed(first, speed) + ",", ",tpad=stop=-1:stop_mode=clone"),
            None => (String::new(), ""),
        };
        let blur_stage = if blurs.is_empty() {
            String::new()
        } else {
            let blur = face_blur_filter(blurs, &format!("{name}fb"));
            let pad = if first.is_none() { "tpad=stop=-1:stop_mode=clone," } else { "" };
            format!("{pad}format=yuv420p,{blur},")
        };
        let mut graph = format!(
            "[{input}]{timed}{blur_stage}{}{mixed}scale={width}:{height}:force_original_aspect_ratio={shape}{back},scale=out_color_matrix=bt709:out_range=tv,format=yuva444p,setsar=1{held}",
            self.cut()
        );
        if is_clear && (self.colours.is_some() || self.round > 0.0) {
            // how clear it is does not change with its colours
            let corners = if self.round > 0.0 {
                format!("[{name}c];{}[{name}d];[{name}c][{name}d]blend=all_mode=multiply", self.corners(size, false))
            } else {
                String::new()
            };
            let _ = write!(
                graph,
                ",split[{name}a][{name}b];[{name}b]alphaextract{corners}[{name}e];[{name}a]format=yuv444p{},format=yuv444p[{name}f];[{name}f][{name}e]alphamerge",
                self.tint()
            );
        } else {
            graph += &self.tint();
            if self.round > 0.0 {
                let corners = self.corners(size, first.is_some());
                let _ = write!(graph, ",format=yuv444p[{name}a];{corners}[{name}b];[{name}a][{name}b]alphamerge");
            }
        }
        graph += ",format=yuva444p";
        let (place, corner) = if let Some((clear, corner)) = stand(poses, size, frame) {
            let repeat = if first.is_some() { String::new() } else { format!(",{}", moves::REPEAT) };
            (format!("{clear},format=yuva420p{repeat}"), corner)
        } else {
            let seen = &poses[..poses.len().min(count as usize)];
            let (moved, (x, y)) = moves::picture(seen, size, frame, &format!("{name}m"), first.is_some());
            (moved, (f64::from(x), f64::from(y)))
        };
        let _ = write!(graph, "{place},trim=end_frame={count},setpts=N+{from}[{name}]");
        (graph, corner)
    }

    /// Lays a film of this size over what is behind it. The result is as large as the frame.
    /// `name` is for the names it needs in the graph.
    pub(crate) fn lay(&self, size: Size, poses: &[Pose], frame: Size, name: &str) -> String {
        let Size { width, height } = frame;
        let (first, under) = match self.behind {
            Backdrop::Color([red, green, blue]) => (
                format!("null[{name}]"),
                format!(
                    "color=0x{red:02x}{green:02x}{blue:02x}:s={width}x{height}:r=30,format=gbrp,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setsar=1,settb=1/30"
                ),
            ),
            Backdrop::Blur => {
                let small = (even(f64::from(width / SMALLER)), even(f64::from(height / SMALLER)));
                let large = (even(f64::from(small.0) * LARGER), even(f64::from(small.1) * LARGER));
                let reach = f64::from(small.0.min(small.1)) * BLUR;
                (
                    format!("split[{name}][{name}copy]"),
                    format!(
                        "[{name}copy]scale={0}:{1}:force_original_aspect_ratio=increase:flags=area,crop={0}:{1},gblur=sigma={reach:.3}:steps=3,crop={2}:{3},scale={width}:{height}:flags=bicubic,setsar=1",
                        large.0, large.1, small.0, small.1
                    ),
                )
            }
        };
        let clear = if self.round > 0.0 {
            format!(
                "[{name}]format=yuv444p[{name}flat];{}[{name}shape];[{name}flat][{name}shape]alphamerge",
                self.corners(size, true)
            )
        } else {
            format!("[{name}]format=yuva444p")
        };
        let (place, corner) = if let Some((clear, corner)) = stand(poses, size, frame) {
            (clear, corner)
        } else {
            (moves::clear(poses, size, frame, name), (0.0, 0.0))
        };
        format!(
            ",{first};{under}[{name}under];{clear}{place}[{name}over];[{name}under][{name}over]overlay=x={}:y={}:format=yuv420",
            corner.0, corner.1
        )
    }
}
