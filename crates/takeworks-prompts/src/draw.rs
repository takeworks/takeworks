//! Drawing the page.

use takeworks_video::Video;

use crate::{Studio, frame, templates, templates::Kit, variety};

/// How the user's own pictures may be used.
pub const IMAGE_RULE: &str = r##"Embed it with an img tag at that path. Keep the picture as it is: you may crop, zoom, tilt slightly, slide, turn it black and white, add a border and shadow. If real people are in it, never distort faces, draw over them, or place them in a scene or act that is not in the picture. If it fits nowhere, leave it out and say so in your final answer."##;

/// Added when satellite pictures are ready.
pub const SATELLITE_NOTE: &str = r##" Exception: this video has a 3D satellite globe ready for scenes about places. Read globe.md before planning scenes and follow it."##;

/// Added when a video has music but no voice.
pub const SILENT_NOTE: &str = r##"

This video has NO voice, only music. The times in narration.json are the pace at which people READ. Words tell the story, so they must be large, clear and stay long enough: each sentence appears as a whole thought, not word by word, exactly as written. Pictures support the words and never crowd them."##;

/// Comes before the photo command.
pub const PHOTO_COMMAND: &str = r##"- The only command you may run:"##;

const SOLIDS: &str = r##"

3D
- A set of real 3D solids with light and shadow is available. Read cutaway.md before you decide. Topics about earth, water, objects or how something works are often clearest as cut-away 3D; build new scenes from the solids. Topics about people, animals, daily life, software or ideas usually are not.
- Do not mix two styles: once you use 3D, no flat outlined drawings on top of it. On 3D only word labels, arrows or thin lines.
- Build ONE main scene first, the hardest one to explain. Photograph 4 to 6 moments and judge it like a strict viewer: is the subject clear and large, are light and materials believable, is it understood with the sound off, is anything cut off, intersecting or floating? Fix it until you like it, then build the others in the same look.
- Neighbouring scenes must clearly differ: another angle, shot size or place, not a slight turn around the same object. Never leave the lower half as a plain slab: lower the camera, move closer or let something happen there.
- Two faces in exactly the same place flicker: keep at least .01 between them or use polygonOffset."##;

const OTHER_FRAME: &str = r##"

THERE IS AN ORIGINAL: original.html is this video in another frame shape, and the person likes it. Read it first. Keep its characters, colours, scene ideas, scene names and timing, and reuse its drawings. Your job is to lay it out again for the new frame: move things, change sizes, draw more background and surroundings so the frame is full. Do not stretch anything, and do not put the old version in the middle with empty sides. Do not edit original.html. Where it hard-codes the old size (1080, 1920, viewBox, 3D canvas), change that to the new one."##;

/// Repeated on every turn, because the user may switch language halfway.
pub fn talk(studio: &Studio, video: &Video) -> String {
    let language = studio.talk_language(video);
    let upper = language.to_uppercase();
    format!(
        "\n\nThe person writes to you in {upper}: from this turn on, everything you say to them is in plain everyday {language}, whatever language you used before. Scene names (data-label) you add are in {language} too; keep existing ones. This does not change the language of the narration, captions or words on screen."
    )
}

/// Scenes that must not change.
pub fn keep_locked(video: &Video) -> String {
    let scenes: Vec<String> =
        video.locked.iter().map(|c| format!("{} (second {:.1} to {:.1})", c.name, c.a, c.b)).collect();
    format!(
        "\n\nLOCKED SCENES, which the person likes: {}. Pictures, colours and movement in them stay exactly as they are; if the voice timing changed, only move them in time. When you edit something shared, check that they did not change with it.",
        scenes.join(", ")
    )
}

fn given_pictures(video: &Video) -> String {
    if video.pictures.is_empty() {
        return String::new();
    }
    let pictures: Vec<String> =
        video.pictures.iter().map(|a| format!("- {}, {}x{}, original name: {}", a.file, a.w, a.h, a.name)).collect();
    format!(
        "\n\nPictures the person gave, in the pictures/ folder (open them before you use them):\n{}\n{IMAGE_RULE}",
        pictures.join("\n")
    )
}

/// The original idea, so wishes about pictures reach whoever draws. For a recorded voice the idea
/// is only a file name, so it is left out.
fn request(video: &Video, footage_note: &str) -> String {
    let is_file_name = video.recorded && !video.voice_swapped;
    let mut text = String::new();
    if !is_file_name && !video.idea.is_empty() {
        text = format!(
            "\n\nWhat the person asked for, word for word:\n<request>\n{}\n</request>\nThe narration is finished, do not change it. But do everything they said about the PICTURE (style, things that must or must not appear, a line that always stays on screen), and where it differs from the general rules below, follow them. List those wishes before you draw, and check each one against the photos when you review.",
            video.idea
        );
    }
    text += &given_pictures(video);
    if !video.in_session {
        text += footage_note;
    }
    text
}

fn review(studio: &Studio) -> String {
    let program = studio.photo_program.display();
    format!(
        r##"Review your work
{PHOTO_COMMAND} {program} <second,second,...>  (up to 24 moments). It photographs those moments, joins them into see-1.jpg and see-2.jpg for you to open, and prints mistakes the machine sees."##
    )
}

fn closing(studio: &Studio, video: &Video) -> String {
    let language = studio.talk_language(video);
    format!(
        r##"- The person is watching you work and may send a message: act on it at once, then carry on, and mention it in your final answer. Before each big step (choosing ideas, drawing, reviewing, fixing) say one or two plain {language} sentences: what you want the viewer to see and why, or what you just noticed is not right yet. No file names, code or technical words.
- Final answer: two or three plain {language} sentences to the person: what you made and what they should look at closely. No file names or technical detail. If you could not take photos, just say you have not been able to check the picture."##
    )
}

fn asked_before(video: &Video) -> String {
    if video.instructions.is_empty() {
        return String::new();
    }
    format!("\n\nThe person asked beforehand:\n- {}", video.instructions.join("\n- "))
}

fn draw_with_paintings(studio: &Studio, video: &Video, footage_note: &str) -> String {
    let (language, name, duration) = (video.language().name(), &video.name, video.duration);
    let (request, review, closing) = (request(video, footage_note), review(studio), closing(studio, video));
    let kept_line = if video.idea.is_empty() { "" } else { " A line the person asked to keep on screen may be added." };
    let pictures = if video.pictures.is_empty() {
        ""
    } else {
        "- Pictures the person gave replace a painting in the part that talks about them: add an image layer with soft edges like the paintings, under the words."
    };
    let text = format!(
        r##"You direct a vertical motivational video in {language}, called "{name}", {duration:.3} seconds long. Read narration.json (every sentence and the second of every word) and paintings.md (the ready-made kit, how to choose paintings, how to cut the words), then write index.html exactly in the form paintings.md gives.{request}

- Before writing, read the whole narration and find: the key sentence, where the idea turns, and what the listener feels in each part. Paintings and emphasised words follow that.
- The video cuts to the music: it builds under the voice, goes silent on the last sentence, then drops, and the painting changes on each beat. The kit matches the beat itself; you choose the paintings for that part (see the section on the drop, "Đoạn thả nhịp").
- No words in the frame except the narration, the top line and the closing words. Add no number, name or fact the narration does not say. The top line must also be true to it.{kept_line}
{pictures}
Sound effects
- Read effects.md. This kind of video needs almost none: at most three low, soft ones, at the opening line, the turn and the last line. When unsure, leave it empty. Music and voice are already there.

{review}
- Photograph the middle of every large-word screen and every scene. Check: does each screen make sense alone, do words cover a face, is the emphasised word the one that carries the meaning, does the painting fit the words, do neighbouring scenes differ? Fix and photograph those places again. One or two rounds is enough.
{closing}"##
    );
    text + &crate::brand::note(studio, video) + &asked_before(video)
}

/// How to draw a whole video. `footage_note` says which of the user's files were made ready for it.
pub fn draw(studio: &Studio, video: &Video, footage_note: &str) -> String {
    if Kit::for_look(studio, video) == Some(Kit::Paintings) {
        return draw_with_paintings(studio, video, footage_note);
    }
    let frame::Advice { shape, captions, layout } = frame::advice(video);
    let (language, title, duration) = (video.language().name(), &video.name, video.duration);
    let (size, talk_language) = (video.frame().size(), studio.talk_language(video));
    let (request, review, closing) = (request(video, footage_note), review(studio), closing(studio, video));
    let weak = if video.language().is_english() {
        r#""and", "the", "a", "of", "to", "is", "that", "with""#
    } else {
        r#""và", "là", "của", "thì", "để", "chỉ""#
    };
    let pictures = if video.pictures.is_empty() { "" } else { "except for the pictures in pictures/, " };
    let footage = if video.footage.is_empty() { "" } else { "except for the files prepared in clips/, " };
    let globe = if variety::is_set(video.globe.as_ref()) { SATELLITE_NOTE } else { "" };
    let text = format!(
        r##"You are both director and artist of a {shape} video in {language}, called "{title}". Read narration.json (every sentence and the second of every word), then write index.html in this folder.{request}

Technical frame
- The page is {size}, {duration:.3} seconds long. Use kit/motion.js and the fonts in kit/. Draw everything else yourself with SVG, HTML or canvas; {pictures}{footage}no outside images, no network.{globe}
- Each scene is an element with class="clip", data-start, data-duration (seconds) and data-label (a short scene name in {talk_language}). Each caption phrase is an element with class="clip cap" and no data-label. The machine shows and hides them by those two numbers. Scenes cover the whole length from second 0 without gaps.
- Everything in a scene that a person would call by a name (the glass, the arrow, the headline, a photo) gets a short data-name in {language}, on the one element that holds all of it: the person sees these names in the editor. No data-name on scenes, captions, backgrounds or small parts.
- All movement lives in ONE Motion.timeline({{paused:true}}), assigned as window.__timelines = {{stage: tl}}. The machine jumps to any second and photographs it, so no setTimeout, requestAnimationFrame, CSS animation or unseeded Math.random. Motion has to, from, fromTo and set with x, y, scale, rotation, opacity, any CSS or attr:{{}}, stagger, repeat, yoyo, keyframes, positions such as "<" and "+=.2", and eases such as power2.out, back.out(1.6), elastic.out(1,.4) or sine.inOut. It has no plugins, and there is no need to read its file. A page that already loads kit/gsap.min.js keeps using gsap.
- Motion replaces the whole transform of what it moves. Never animate an SVG element that has a transform attribute: put that attribute on an outer <g> and animate an inner <g> from 0. Otherwise the part jumps to the top left corner.

Tell it with pictures
- Before writing, list the scenes: what the sentence says, what the viewer must SEE happen, what carries over into the next scene. It must be understood with the sound off.
- Show actions, not still objects with a label. Anything that returns keeps its shape and colour through the whole video.
- When the narration is about a person doing something, show that person doing it, recognisable in every scene, not a name or a symbol. Real people are drawn as simple characters, never an attempt at their real face. When it is about software, an idea or a number, show the interface, the words or the number itself instead of inventing characters.
- One composition (same things, same angle, same size) at most twice. Coming back to a place needs a new angle or something new happening.
- The area under the captions is part of the scene too. No plain block of colour covers more than a third of the frame unless the look you chose is built on empty space.
- If the end has no words, something must still happen to close the video.
- Large pictures that use the frame. At least two things happen per scene, exactly when the words mention them. Vary shot size: wide, medium, close.
- When words slide in behind a mask (overflow hidden), give the mask at least .25em of padding above and below: accents and dots under Vietnamese letters get cut otherwise.
- Few words in the picture: only real names or the key number, unless the look you chose is made of type. No corner labels, scene numbers or decorative badges.
- NEVER show a number, date, name or fact the narration does not say. A clock gets marks, not numerals.
- Captions: phrases of 2 to 6 words timed to the voice, exactly as spoken. Each phrase makes sense alone: always break at commas and full stops, never carry one word over from the previous clause, never split a compound or a name, never end a phrase on {weak}. {captions}{layout}

Sound effects
- After drawing, read effects.md and place effects in index.html at the exact second something happens on screen. Few and right: only things the viewer is looking at. Music and voice are already there, leave them alone.

{review}
- When everything is written, photograph it, look at every frame, fix, and photograph the fixed places again. Two or three rounds are enough.
- When reviewing, put the scenes side by side and ask: has everything the narration names appeared, do any two scenes look alike, is any scene empty or still? If so, draw that scene again instead of nudging things.
{closing}"##
    );
    [
        text,
        variety::art(studio, video),
        variety::product(studio, video),
        variety::launch_kit(studio, video),
        if video.copied_from.is_some() { OTHER_FRAME } else { "" }.to_owned(),
        if video.use_3d { SOLIDS } else { "" }.to_owned(),
        format!("\n\nLANGUAGE: every caption and word on screen is in {language}."),
        templates::look_brief(studio, video),
        crate::brand::note(studio, video),
        asked_before(video),
    ]
    .concat()
}
