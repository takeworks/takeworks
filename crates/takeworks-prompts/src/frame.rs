//! Advice that depends on the shape of the frame.

use takeworks_video::Video;

pub(crate) struct Advice {
    /// Vertical, landscape or square.
    pub shape: &'static str,
    /// Where captions go.
    pub captions: String,
    /// How to compose, as one more line of the list.
    pub layout: String,
}

pub(crate) fn advice(video: &Video) -> Advice {
    let frame = video.frame();
    let (w, h, name) = (frame.width, frame.height, frame.ratio());
    if frame == takeworks_video::Frame::VERTICAL {
        return Advice {
            shape: "vertical",
            captions: "Keep them in one fixed place around y=1380, 60 to 72 px, readable on any background, at most 2 lines, between x 70 and 920. The main subject is never under them. Words stay at least 40 px from the edges. The app reserves no space for the bars and buttons of TikTok, Reels or Shorts unless a LAYOUT RULE below asks for it, so never move or shrink words because of them.".to_owned(),
            layout: String::new(),
        };
    }
    // 13% of the width, rounded
    let margin = if w == 1080 { 60 } else { (w * 13 + 50) / 100 };
    let is_wide = w > 1080;
    let (size, lines) =
        if is_wide { ("50 to 58", "one line, two only when very long") } else { ("54 to 64", "at most 2 lines") };
    let captions = format!(
        "Keep them in one fixed place, centred, around y={}, {size} px, readable on any background, {lines}, between x {margin} and {}. The main subject is never under them. Words stay at least 60 px from the edges.",
        h - 130,
        w - margin
    );
    let (shape, how) = match w.cmp(&h) {
        std::cmp::Ordering::Greater => (
            "landscape",
            format!(
                "a LANDSCAPE {name} frame, so compose for width: two things facing each other, movement from left to right, wide shots that show the place, close-ups with the subject a third off centre and the background working in the rest. Do not stack everything in a middle column with empty sides."
            ),
        ),
        std::cmp::Ordering::Equal => (
            "square",
            "a SQUARE frame: one large subject in the middle or two side by side, not many layers.".to_owned(),
        ),
        std::cmp::Ordering::Less => {
            ("vertical", format!("a {name} frame, shorter than a TikTok video: one large subject, at most two layers."))
        }
    };
    Advice { shape, captions, layout: format!("\n- This is {how}") }
}
