//! Does what a command asks for.

use crate::{
    Behind, Caption, CaptionLook, Command, FPS, Figure, Fit, Item, Kind, Look, Media, Placed, Property, SHORTEST,
    Shape, Speed, Style, TextLook, Timeline, Track, Values,
    follow::{Places, follow},
    limits::LATEST,
};

/// How long a new photo or text stays, in pictures.
const PHOTO: u32 = 3 * FPS;
/// How long a new caption stays, in pictures.
const CAPTION: u32 = 2 * FPS;
/// How large a clip or a photo is when it is laid over the others, so that they are still seen.
const OVER: f64 = 0.6;
/// The most items on one timeline, and the most captions.
const MOST: usize = 1000;
const MOST_CAPTIONS: usize = 5000;

/// Why a change was not made. Nothing changed then.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    /// The item is not there any more.
    #[error("This part is no longer on the timeline")]
    NoItem,
    /// The file is not there.
    #[error("This file is not in the video")]
    NoMedia,
    /// Somebody wants this row to stay as it is.
    #[error("This row is locked. Unlock it first")]
    Locked,
    /// Only layers lie over each other.
    #[error("Only what lies over the main row can be ordered like that")]
    NoLayer,
    /// Only the main track has a background.
    #[error("Only the main row has something behind it")]
    NothingBehind,
    /// Only objects have these values.
    #[error("Only objects can be changed like that")]
    NoShape,
    /// Without a main track there would be no video.
    #[error("Something has to stay on the main row")]
    LastPicture,
    /// Pictures and sounds have their own tracks.
    #[error("That does not fit on this track")]
    WrongTrack,
    /// Only text has words and a place in the frame.
    #[error("Only text can be changed like that")]
    NoText,
    /// Only a recording that was made with its clicks knows them.
    #[error("Only screen recordings on the main row know where somebody clicked")]
    NoClicks,
    /// A hand put it where it is.
    #[error("The place, zoom or points of this part were set by hand. Following the clicks would replace them")]
    PlacedByHand,
    /// Only clips and photos have a picture of their own.
    #[error("Only clips and photos can be changed like that")]
    NoPicture,
    /// Photos, words and objects have no speed.
    #[error("Only clips and sounds can be faster or slower")]
    NoSpeed,
    /// Only between two parts of the main track something can go over into the next.
    #[error("Only clips, photos and scenes that follow each other can have a transition")]
    NoCut,
    /// The first part has nothing to come from.
    #[error("Nothing comes before this part, so there is no transition")]
    NothingBefore,
    /// What is on the page of a scene is changed on the page.
    #[error("This cannot be done to a drawn scene. Change the scene itself")]
    DrawnScene,
    /// Only captions have words with a time.
    #[error("Only captions can be changed like that")]
    NoCaption,
    /// There is nothing a caption could belong to.
    #[error("Nothing is said here that a caption could belong to")]
    NoSpeech,
    /// Captions belong to a file, so only those of the same one can be joined.
    #[error("Only captions of the same clip can be joined")]
    OtherSpeech,
    /// Captions keep still, and a sound has no place in the frame.
    #[error("This cannot move like that")]
    NotMovable,
    /// Keys are set where the item is.
    #[error("This part is not there at that moment")]
    NotThere,
    /// There is no key at this picture.
    #[error("There is no point at that moment")]
    NoKey,
    /// A text without words would be nothing to see.
    #[error("Write something first")]
    NoWords,
    /// Both halves have to be long enough to see.
    #[error("Too close to the edge to split")]
    TooShort,
    /// There are too many items.
    #[error("The timeline is full")]
    Full,
    /// Only clips and own recordings with sound can use clearer voice.
    #[error("Only clips and your own recordings with sound can use clearer voice")]
    NoVoice,
    /// It was read before somebody else changed it.
    #[error("The timeline changed in the meantime. Read it again")]
    Outdated,
}

impl Item {
    /// A clip or a photo that lies over others is smaller, and all of it is seen.
    fn lie_over(&mut self) {
        (self.fit, self.scale) = (Fit::Fit, OVER);
    }

    /// Whether nobody has given it a place or a size yet.
    fn is_as_new(&self) -> bool {
        let usual = Self::default();
        (self.x, self.y, self.scale, self.rotation) == (usual.x, usual.y, usual.scale, usual.rotation)
            && self.keys.keys().all(|property| *property == Property::Volume)
    }
}

impl Timeline {
    /// Makes all these changes, or none. `base`: the revision they were made for. `None`: whatever is there now.
    pub fn apply(&mut self, commands: &[Command], base: Option<u64>) -> Result<(), Refused> {
        if base.is_some_and(|base| base != self.revision) {
            return Err(Refused::Outdated);
        }
        let mut new = self.clone();
        for command in commands {
            new.change(command)?;
        }
        new.follow_again();
        let captions = new.items.iter().filter(|item| item.track == Track::Captions).count();
        let is_full = new.items.len() - captions > MOST || captions > MOST_CAPTIONS;
        if is_full || (new.frames() > LATEST && new.frames() > self.frames()) {
            return Err(Refused::Full);
        }
        if new.items != self.items || new.fixes != self.fixes {
            new.revision += 1;
            *self = new;
        }
        Ok(())
    }

    fn change(&mut self, command: &Command) -> Result<(), Refused> {
        let (before, first_new) = (Places::of(self), self.next);
        self.check_locks(command)?;
        match command {
            Command::Add { media, track, index, start, row, new_row } => {
                self.add(media, *track, *index, *start, (*row, *new_row))?
            }
            Command::AddText { start, length, row, new_row, text } => {
                self.add_text(*start, *length, (*row, *new_row), text)?
            }
            Command::AddShape { figure, start, length, row, new_row, look } => {
                self.add_shape(*figure, (*start, *length), (*row, *new_row), look)?
            }
            Command::Order { ids, to } => self.order(ids, *to)?,
            Command::Row { track, row, look } => self.change_row(*track, *row, *look),
            Command::PageSound { .. } if self.is_track_locked(Track::Main) => return Err(Refused::Locked),
            Command::PageSound { part, volume, silent } => self.change_page_sound(*part, *volume, *silent)?,
            Command::AddCaption { start, length, text } => return self.add_caption(*start, *length, text),
            Command::SplitCaption { id, word } => return self.split_caption(id, *word),
            Command::JoinCaptions { ids } => return self.join_captions(ids),
            Command::Move { id, index, start, track, row, new_row } => {
                self.move_item(id, *index, *start, *track, (*row, *new_row))?
            }
            Command::Trim { id, from, length, start } => self.trim(id, *from, *length, *start)?,
            Command::Speed { ids, speed } => self.play_at(ids, *speed)?,
            Command::Transition { ids, way, length, blend_sound } => {
                return self.go_over(ids, *way, *length, *blend_sound);
            }
            // nothing moves
            Command::Split { id, at } => return self.split(id, *at),
            Command::Delete { ids } => {
                self.all(ids)?;
                self.items.retain(|item| !ids.contains(&item.id));
            }
            Command::Duplicate { ids } => self.duplicate(ids)?,
            Command::Set { ids, look } => return self.set(ids, look),
            Command::Key { id, at, ease, values } => return self.set_key(id, *at, values, *ease),
            Command::MoveKey { id, at, to } => return self.move_key(id, *at, *to),
            Command::DeleteKey { id, at, property } => return self.delete_key(id, *at, *property),
            Command::Animate { ids, motion } => return self.animate(ids, *motion),
            Command::FollowClicks { ids, strength, replace, frame } => {
                return self.follow_clicks(ids, *strength, *frame, *replace);
            }
            Command::CutWords { ranges } => {
                for step in crate::cut_words(self, ranges)? {
                    self.change(&step)?;
                }
                return Ok(());
            }
            Command::FixWords { fixes } => return self.fix_words(fixes),
            Command::Bleep { ranges, style, ids, clear } => return self.bleep(ranges, *style, ids, *clear),
            Command::BlurFaces { ids, mode, strength, start, end } => {
                return self.blur_faces(ids, *mode, *strength, *start, *end);
            }
        }
        // what was put somewhere makes way for what was there
        let mut changed: Vec<String> = match command {
            Command::Move { id, .. } | Command::Trim { id, .. } => vec![id.clone()],
            Command::Speed { ids, .. } => ids.clone(),
            _ => Vec::new(),
        };
        follow(self, &before, &changed);
        changed.extend((first_new + 1..=self.next).map(|number| format!("i{number}")));
        self.settle(&changed);
        Ok(())
    }

    /// Nothing on a locked row can be changed, only the row itself.
    fn check_locks(&self, command: &Command) -> Result<(), Refused> {
        let ids = match command {
            Command::Move { id, .. }
            | Command::Trim { id, .. }
            | Command::Split { id, .. }
            | Command::SplitCaption { id, .. }
            | Command::Key { id, .. }
            | Command::MoveKey { id, .. }
            | Command::DeleteKey { id, .. } => std::slice::from_ref(id),
            Command::JoinCaptions { ids }
            | Command::Delete { ids }
            | Command::Duplicate { ids }
            | Command::Order { ids, .. }
            | Command::Speed { ids, .. }
            | Command::Transition { ids, .. }
            | Command::Animate { ids, .. }
            | Command::FollowClicks { ids, .. }
            | Command::Set { ids, .. }
            | Command::BlurFaces { ids, .. } => ids,
            Command::Add { .. }
            | Command::AddText { .. }
            | Command::AddShape { .. }
            | Command::AddCaption { .. }
            | Command::PageSound { .. }
            | Command::Row { .. }
            | Command::CutWords { .. }
            | Command::FixWords { .. }
            | Command::Bleep { .. } => &[],
        };
        let is_locked = self.items.iter().any(|item| item.locked && ids.contains(&item.id));
        if is_locked { Err(Refused::Locked) } else { Ok(()) }
    }

    pub(crate) fn position(&self, id: &str) -> Result<usize, Refused> {
        self.items.iter().position(|item| item.id == id).ok_or(Refused::NoItem)
    }

    fn all(&self, ids: &[String]) -> Result<(), Refused> {
        ids.iter().try_for_each(|id| self.position(id).map(drop))
    }

    /// Puts an item at this place of the main track.
    fn insert_main(&mut self, item: Item, index: Option<usize>) {
        let main = self.items.iter().enumerate().filter(|(_, item)| item.track == Track::Main);
        let place = index.and_then(|index| main.map(|(place, _)| place).nth(index));
        self.items.insert(place.unwrap_or(self.items.len()), item);
    }

    fn add(
        &mut self,
        media: &str,
        track: Option<Track>,
        index: Option<usize>,
        start: u32,
        row: (Option<u32>, bool),
    ) -> Result<(), Refused> {
        let media = self.media(media).ok_or(Refused::NoMedia)?.clone();
        let is_sound = media.kind == Kind::Audio;
        let track = track.unwrap_or(if is_sound { Track::Effects } else { Track::Main });
        if track == Track::Captions || is_sound != matches!(track, Track::Music | Track::Effects) {
            return Err(Refused::WrongTrack);
        }
        if track == Track::Layer {
            // the page an agent drew is under everything
            if media.kind == Kind::Scene {
                return Err(Refused::DrawnScene);
            }
        } else if self.is_track_locked(track) {
            return Err(Refused::Locked);
        }
        let length = if media.frames == 0 { PHOTO } else { media.frames };
        let mut item = Item { id: self.new_id('i'), track, media: media.id.clone(), start, length, ..Item::default() };
        item.keep_within(&media);
        if track == Track::Layer {
            item.lie_over();
            return self.add_layer(item, row);
        }
        if is_sound {
            self.items.push(item)
        } else {
            self.insert_main(item, index)
        }
        Ok(())
    }

    fn add_layer(&mut self, item: Item, (row, is_new): (Option<u32>, bool)) -> Result<(), Refused> {
        self.items.push(item);
        let place = self.items.len() - 1;
        self.keep_within(place)?;
        self.find_row(place, row, is_new)
    }

    fn add_shape(
        &mut self,
        figure: Figure,
        (start, length): (u32, Option<u32>),
        row: (Option<u32>, bool),
        look: &Look,
    ) -> Result<(), Refused> {
        let (id, length) = (self.new_id('i'), length.unwrap_or(PHOTO));
        let shape = Some(Shape::new(figure));
        self.add_layer(Item { id: id.clone(), track: Track::Layer, start, length, shape, ..Item::default() }, row)?;
        self.set(&[id], look)
    }

    fn add_text(
        &mut self,
        start: u32,
        length: Option<u32>,
        row: (Option<u32>, bool),
        look: &TextLook,
    ) -> Result<(), Refused> {
        let text = look.style.unwrap_or(Style::Title).text("");
        let id = self.new_id('i');
        let length = length.unwrap_or(PHOTO);
        let mut item = Item { id, track: Track::Layer, start, length, text: Some(text), ..Item::default() };
        // without words the change below would be none, and nobody would notice
        TextLook { words: Some(look.words.clone().unwrap_or_default()), ..look.clone() }.change(&mut item)?;
        self.add_layer(item, row)
    }

    fn move_item(
        &mut self,
        id: &str,
        index: Option<usize>,
        start: Option<u32>,
        track: Option<Track>,
        (row, is_new): (Option<u32>, bool),
    ) -> Result<(), Refused> {
        let place = self.position(id)?;
        let is_main = self.items[place].track == Track::Main;
        if is_main && track == Some(Track::Layer) {
            return self.lift(place, start, (row, is_new));
        }
        if self.items[place].track == Track::Layer && track == Some(Track::Main) {
            return self.put_down(place, index);
        }
        // only a sound has two tracks it can be on
        let has_choice = |track| matches!(track, Track::Music | Track::Effects);
        let old = self.items[place].track;
        if track.is_some_and(|track| track != old && !(has_choice(track) && has_choice(old))) {
            return Err(Refused::WrongTrack);
        }
        if is_main {
            if index.is_some() {
                let item = self.items.remove(place);
                self.insert_main(item, index);
            }
            return Ok(());
        }
        if old == Track::Captions {
            if let Some(start) = start {
                let (now, speed) = self.seen_from(id).ok_or(Refused::NoSpeech)?;
                let item = &mut self.items[place];
                item.from = speed.file((speed.played(item.from) + start).saturating_sub(now));
            }
            return self.keep_within(place);
        }
        let item = &mut self.items[place];
        item.track = track.unwrap_or(item.track);
        item.start = start.unwrap_or(item.start);
        if track.is_some_and(|track| track != old) && self.items.iter().any(|x| Some(x.track) == track && x.locked) {
            return Err(Refused::Locked);
        }
        self.keep_within(place)?;
        if old == Track::Layer && (row.is_some() || is_new) { self.find_row(place, row, is_new) } else { Ok(()) }
    }

    /// Takes a clip or a photo from the main track and lays it over the others.
    fn lift(&mut self, place: usize, start: Option<u32>, row: (Option<u32>, bool)) -> Result<(), Refused> {
        let id = self.items[place].id.clone();
        let was = self.placed().iter().find(|part| part.item.id == id).ok_or(Refused::NoItem)?.start;
        if self.media(&self.items[place].media).is_some_and(Media::is_scene) {
            return Err(Refused::DrawnScene);
        }
        if self.items.iter().filter(|item| item.track == Track::Main).count() == 1 {
            return Err(Refused::LastPicture);
        }
        let mut item = self.items.remove(place);
        (item.track, item.start, item.behind) = (Track::Layer, start.unwrap_or(was), Behind::default());
        // over other things it is a small picture that shows all of itself
        if item.follows.is_some_and(|follow| !follow.by_hand) {
            item.unfollow();
        }
        item.follows = None;
        if item.is_as_new() {
            item.lie_over();
        }
        self.add_layer(item, row)
    }

    /// Puts a layer between the others on the main track.
    fn put_down(&mut self, place: usize, index: Option<usize>) -> Result<(), Refused> {
        if self.items[place].media.is_empty() {
            return Err(Refused::WrongTrack);
        }
        if self.is_track_locked(Track::Main) {
            return Err(Refused::Locked);
        }
        let mut item = self.items.remove(place);
        (item.track, item.start, item.row) = (Track::Main, 0, 0);
        let mut new = item.clone();
        (new.fit, new.scale) = (Fit::Fill, 1.0);
        new.lie_over();
        if new == item {
            (item.fit, item.scale) = (Fit::Fill, 1.0);
        }
        self.insert_main(item, index);
        Ok(())
    }

    pub(crate) fn keep_within(&mut self, place: usize) -> Result<(), Refused> {
        let media = self.file_of(&self.items[place]).ok_or(Refused::NoMedia)?.clone();
        self.items[place].keep_within(&media);
        Ok(())
    }

    fn trim(&mut self, id: &str, from: u32, length: u32, start: Option<u32>) -> Result<(), Refused> {
        let place = self.position(id)?;
        let old = self.items[place].clone();
        let item = &mut self.items[place];
        if item.track == Track::Captions {
            item.stretch(from, length);
            return self.keep_within(place);
        }
        (item.from, item.length) = (from, length);
        let has_pictures = self.file_of(&old).is_some_and(|media| media.frames > 0);
        let item = &mut self.items[place];
        if item.track == Track::Layer && !has_pictures {
            item.start = start.unwrap_or(item.start);
            item.shift_keys(i64::from(item.start) - i64::from(old.start));
            return self.keep_within(place);
        }
        self.keep_within(place)?;
        let item = &mut self.items[place];
        if item.track != Track::Main {
            // what is heard stays where it was in the video
            let from = item.from.max(old.from.saturating_sub(old.start));
            item.length = (item.from + item.length).saturating_sub(from).max(SHORTEST);
            item.from = from;
            item.start = (old.start + from) - old.from;
            self.keep_within(place)?;
        }
        Ok(())
    }

    fn split(&mut self, id: &str, at: u32) -> Result<(), Refused> {
        let item = &self.items[self.position(id)?];
        if item.track == Track::Captions {
            let line = self.captions().into_iter().find(|line| line.item.id == id && line.start <= at && at < line.end);
            let at = line.ok_or(Refused::TooShort).map(|line| line.picture(at))?;
            return self.split_caption(id, item.word_at(at.saturating_sub(item.from)));
        }
        let start = self.placed().iter().find(|placed| placed.item.id == id).ok_or(Refused::NoItem)?.start;
        let place = self.position(id)?;
        let first = at.checked_sub(start).filter(|first| *first >= SHORTEST).ok_or(Refused::TooShort)?;
        let old = self.items[place].clone();
        let second = old.length.checked_sub(first).filter(|second| *second >= SHORTEST).ok_or(Refused::TooShort)?;
        let is_photo = self.media(&old.media).is_none_or(|media| media.frames == 0);
        let mut new = Item {
            id: self.new_id('i'),
            from: if is_photo { 0 } else { old.from + first },
            start: if old.track == Track::Main { 0 } else { old.start + first },
            length: second,
            fade_in: 0,
            transition: None,
            ..old.clone()
        };
        if let Some(media) = self.media(&old.media).filter(|media| media.is_scene()) {
            // it holds its last picture there, and movement goes on
            new.from = new.from.min(media.frames - 1);
            new.shift_keys(i64::from(old.from + first) - i64::from(new.from));
        }
        new.fade_out = new.fade_out.min(second);
        if is_photo {
            new.shift_keys(i64::from(first));
        }
        let item = &mut self.items[place];
        (item.length, item.fade_in, item.fade_out) = (first, old.fade_in.min(first), 0);
        self.items.insert(place + 1, new);
        Ok(())
    }

    fn duplicate(&mut self, ids: &[String]) -> Result<(), Refused> {
        self.all(ids)?;
        for id in ids {
            let place = self.position(id)?;
            let old = self.items[place].clone();
            if old.track == Track::Captions {
                // it is seen wherever its words are heard already
                continue;
            }
            let start = if old.track == Track::Main { 0 } else { old.start + old.length };
            let new = Item { id: self.new_id('i'), start, transition: None, ..old };
            self.items.insert(place + 1, new);
        }
        Ok(())
    }

    /// The first picture of the video that shows this caption, without what a cut or the next caption hides.
    /// Also the speed of what it belongs to.
    fn seen_from(&self, id: &str) -> Option<(u32, Speed)> {
        let line = self.captions().into_iter().find(|line| line.item.id == id)?;
        Some((line.start.saturating_sub(line.hidden()), line.speed))
    }

    fn add_caption(&mut self, start: u32, length: Option<u32>, look: &TextLook) -> Result<(), Refused> {
        let is_here = |part: &&Placed| part.start <= start && start < part.end();
        let placed = self.placed();
        let has_captions = |media: &str| self.items.iter().any(|x| x.track == Track::Captions && x.media == media);
        // what is captioned already comes first, then the picture, then a sound
        let heard = placed.iter().filter(is_here).filter(|part| part.media.sound);
        let host = heard.min_by_key(|part| (!has_captions(&part.media.id), part.item.track != Track::Main));
        let host = host.ok_or(Refused::NoSpeech)?;
        let (media, from) = (host.media.id.clone(), host.picture(start - host.start));
        let length = host.item.speed.file(length.unwrap_or(CAPTION));
        let like = self.captions().into_iter().min_by_key(|line| line.start.abs_diff(start)).map(|line| line.item);
        let mut item = like.cloned().unwrap_or_else(|| {
            let (at_once, light) = CaptionLook::default().pace();
            let caption = Some(Caption { at_once, light, ..Caption::default() });
            Item { text: Some(CaptionLook::default().text("")), caption, ..Item::default() }
        });
        item = Item { track: Track::Captions, media, from, length, ..item };
        if let (Some(text), Some(caption)) = (&mut item.text, &mut item.caption) {
            text.words.clear();
            caption.words.clear();
        }
        TextLook { words: Some(look.words.clone().unwrap_or_default()), ..look.clone() }.change(&mut item)?;
        item.id = self.new_id('i');
        self.items.push(item);
        self.keep_within(self.items.len() - 1)
    }

    fn split_caption(&mut self, id: &str, word: usize) -> Result<(), Refused> {
        let place = self.position(id)?;
        let item = &self.items[place];
        item.caption.as_ref().ok_or(Refused::NoCaption)?;
        let (first, second) = item.split_words(word).ok_or(Refused::TooShort)?;
        if first.length < SHORTEST || second.length < SHORTEST {
            return Err(Refused::TooShort);
        }
        let second = Item { id: self.new_id('i'), ..second };
        self.items[place] = first;
        self.items.insert(place + 1, second);
        Ok(())
    }

    fn join_captions(&mut self, ids: &[String]) -> Result<(), Refused> {
        self.all(ids)?;
        let mut all: Vec<Item> = self.items.iter().filter(|item| ids.contains(&item.id)).cloned().collect();
        all.sort_by_key(|item| item.from);
        let Some((first, others)) = all.split_first() else { return Ok(()) };
        if all.iter().any(|item| item.caption.is_none()) {
            return Err(Refused::NoCaption);
        }
        if others.iter().any(|item| item.media != first.media) {
            return Err(Refused::OtherSpeech);
        }
        let mut joined = first.clone();
        others.iter().for_each(|next| joined.join(next));
        self.items.retain(|item| item.id == joined.id || !ids.contains(&item.id));
        let place = self.position(&joined.id)?;
        self.items[place] = joined;
        self.keep_within(place)
    }

    fn set(&mut self, ids: &[String], look: &Look) -> Result<(), Refused> {
        for id in ids {
            let place = self.position(id)?;
            let media = self.file_of(&self.items[place]).ok_or(Refused::NoMedia)?.clone();
            let item = &mut self.items[place];
            look.picture.change(item, &media)?;
            look.shape.change(item)?;
            if let Some(fit) = look.fit {
                // it was asked for as a whole, so there is nothing to follow any more
                if item.follows.is_some_and(|follow| !follow.by_hand) {
                    item.unfollow();
                }
                item.fit = fit;
            }
            item.muted = look.muted.unwrap_or(item.muted);
            item.steps_back = look.steps_back.unwrap_or(item.steps_back);
            if let Some(clear_voice) = look.clear_voice {
                if !clear_voice.is_off() && !media.can_clear_voice() {
                    return Err(Refused::NoVoice);
                }
                item.clear_voice = clear_voice;
            }
            item.fade_in = look.fade_in.unwrap_or(item.fade_in);
            item.fade_out = look.fade_out.unwrap_or(item.fade_out);
            let is_shown = matches!(item.track, Track::Main | Track::Layer);
            let Look { volume, scale, rotation, opacity, text, .. } = look;
            if !is_shown && (scale.is_some() || rotation.is_some() || opacity.is_some()) {
                return Err(Refused::NotMovable);
            }
            let (x, y) = if is_shown { (text.x, text.y) } else { (None, None) };
            item.hold(&Values { x, y, scale: *scale, rotation: *rotation, opacity: *opacity, volume: *volume });
            if x.or(y).or(*scale).is_some() {
                item.is_changed_by_hand();
            }
            if is_shown && item.text.is_none() {
                // a place is all it has in common with a text
                TextLook { x: None, y: None, ..text.clone() }.change(item)?;
            } else {
                text.change(item)?;
            }
            self.keep_within(place)?;
        }
        Ok(())
    }
}
