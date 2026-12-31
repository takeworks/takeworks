//! Scenes an agent drew. The page they are on is never cut: an item says which pictures of the page it shows.

use crate::{
    Copy, History, Item, Kind, Media, PageLevels, Timeline, Track,
    follow::{Places, follow},
};

/// Before the name of a scene, in [`Media::footage`].
const SCENE: &str = "scene:";
/// The music the app made for the page, in [`Media::footage`].
const MUSIC: &str = "page:music";
/// Name of its copy.
const MUSIC_CLIP: &str = "page-music";

/// A scene on the page. Counted in pictures.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageScene {
    /// Its label.
    pub name: String,
    /// Its first picture on the page.
    pub first: u32,
    /// Its length.
    pub frames: u32,
}

/// Everything a page has.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Page {
    /// Its scenes, in order.
    pub scenes: Vec<PageScene>,
    /// Length of the music, when it is a track of its own.
    pub music: Option<u32>,
}

impl Media {
    /// Whether an agent drew it.
    pub fn is_scene(&self) -> bool {
        self.kind == Kind::Scene
    }

    /// Whether it is the music that was made for the page.
    pub fn is_page_music(&self) -> bool {
        self.footage == MUSIC
    }
}

impl Timeline {
    /// The page as it was drawn.
    pub fn of_page(page: &Page) -> Self {
        let mut timeline = Self::default();
        timeline.read_page(page);
        timeline.items = timeline.as_drawn();
        timeline
    }

    /// Whether the video is still what the agent drew, so that nothing has to be arranged.
    pub fn is_as_drawn(&self) -> bool {
        let is_whole = |(item, drawn): (&Item, &Item)| *item == Item { id: item.id.clone(), ..drawn.clone() };
        let drawn = self.items_as_drawn();
        !drawn.is_empty() && self.items.len() == drawn.len() && self.items.iter().zip(&drawn).all(is_whole)
    }

    /// The page was drawn again. Scenes are found by their names, and what the user did with them stays, also in
    /// the steps to go back to. A new scene comes after the one it follows on the page.
    pub fn follow_page(&mut self, page: &Page, history: &mut History) {
        let (old, before) = (self.media.clone(), self.items.clone());
        let mut lists = vec![std::mem::take(&mut self.items)];
        lists.extend(history.lists_mut().map(std::mem::take));
        let mut were_drawn = Vec::new();
        for list in &mut lists {
            std::mem::swap(&mut self.items, list);
            were_drawn.push(self.is_as_drawn());
            std::mem::swap(&mut self.items, list);
        }
        let added = self.read_page(page);
        let drawn = self.as_drawn();
        for (list, was_drawn) in lists.iter_mut().zip(were_drawn) {
            if was_drawn {
                list.clone_from(&drawn);
                continue;
            }
            std::mem::swap(&mut self.items, list);
            self.fit_to_page(&old, &added, &drawn);
            std::mem::swap(&mut self.items, list);
        }
        let mut lists = lists.into_iter();
        self.items = lists.next().unwrap_or_default();
        for (place, list) in history.lists_mut().zip(lists) {
            *place = list;
        }
        self.revision += u64::from(self.items != before || self.media != old);
    }

    /// Takes over what is on the page. The answer: ids of the scenes that were not there before, and of the music when
    /// it was in the sound of the scenes until now.
    fn read_page(&mut self, page: &Page) -> Vec<String> {
        let keys = keys(&page.scenes);
        let known: Vec<String> = self.scenes().map(|media| media.footage.clone()).collect();
        let mut added = Vec::new();
        for (i, (scene, key)) in page.scenes.iter().zip(&keys).enumerate() {
            let found = self.media.iter().position(|media| media.footage == *key);
            // a scene with another name in the same place is the same scene
            let renamed = || {
                let old = known.get(i).filter(|old| known.len() == keys.len() && !keys.contains(old))?;
                self.media.iter().position(|media| media.footage == *old)
            };
            let place = found.or_else(renamed).unwrap_or_else(|| {
                let id = self.new_id('m');
                added.push(id.clone());
                self.media.push(Media { clip: format!("scene-{id}"), id, ..Media::default() });
                self.media.len() - 1
            });
            let media = &mut self.media[place];
            (media.kind, media.copy, media.sound) = (Kind::Scene, Copy::Ready, true);
            media.footage.clone_from(key);
            media.name.clone_from(&scene.name);
            (media.first, media.frames) = (scene.first, scene.frames.max(1));
            media.problem.clear();
        }
        for media in self.media.iter_mut().filter(|media| media.is_scene() && !keys.contains(&media.footage)) {
            media.copy = Copy::Failed;
        }
        let place = self.media.iter().position(Media::is_page_music);
        match (page.music, place) {
            (Some(frames), Some(place)) => (self.media[place].frames, self.media[place].copy) = (frames, Copy::Ready),
            (Some(frames), None) => {
                let id = self.new_id('m');
                added.push(id.clone());
                let (clip, footage, name) = (MUSIC_CLIP.into(), MUSIC.into(), "Music".into());
                self.media.push(Media {
                    id,
                    kind: Kind::Audio,
                    clip,
                    footage,
                    name,
                    frames,
                    sound: true,
                    ..Media::default()
                });
            }
            (None, Some(place)) => self.media[place].copy = Copy::Failed,
            (None, None) => {}
        }
        added
    }

    /// The scenes that are on the page now, in its order.
    fn scenes(&self) -> impl Iterator<Item = &Media> {
        let mut scenes: Vec<_> = self.media.iter().filter(|m| m.is_scene() && m.copy == Copy::Ready).collect();
        scenes.sort_by_key(|media| media.first);
        scenes.into_iter()
    }

    /// The page with nothing changed. The items have no ids.
    fn items_as_drawn(&self) -> Vec<Item> {
        let scenes = self.scenes().map(|media| (media, Track::Main));
        let music = self.media.iter().filter(|media| media.is_page_music() && media.copy == Copy::Ready);
        let all = scenes.chain(music.map(|media| (media, Track::Music)));
        all.map(|(media, track)| Item { track, media: media.id.clone(), length: media.frames, ..Item::default() })
            .collect()
    }

    fn as_drawn(&mut self) -> Vec<Item> {
        let mut items = self.items_as_drawn();
        for item in &mut items {
            item.id = self.new_id('i');
        }
        items
    }

    /// Fits the items to the scenes as they are now. `old`: the files before.
    fn fit_to_page(&mut self, old: &[Media], added: &[String], drawn: &[Item]) {
        let places = Places::of(self);
        for i in 0..self.items.len() {
            let find = |all: &[Media]| all.iter().find(|media| media.id == self.items[i].media).cloned();
            let Some((before, now)) = find(old).zip(find(&self.media)) else { continue };
            if !(now.is_scene() || now.is_page_music()) || now.copy == Copy::Failed {
                continue;
            }
            let item = &mut self.items[i];
            if item.track != Track::Captions && item.from == 0 && item.length == before.frames {
                item.length = now.frames;
            }
            item.keep_within(&now);
        }
        for (i, new) in drawn.iter().enumerate().filter(|(_, item)| added.contains(&item.media)) {
            let previous = i.checked_sub(1).map(|i| &drawn[i].media);
            let is_shown = |item: &Item, media: &String| item.track != Track::Captions && item.media == *media;
            let place = previous.and_then(|media| self.items.iter().rposition(|item| is_shown(item, media)));
            let mut new = new.clone();
            if new.track == Track::Music {
                // it was in the sound of the scenes, so what was set for all of it counts for each part now
                let whole = self.page_levels().whole;
                (new.volume, new.muted) = (whole.volume, whole.silent);
                self.set_page_levels(PageLevels { voice: whole, effects: whole, ..PageLevels::default() });
            }
            self.items.insert(place.map_or(0, |place| place + 1), new);
        }
        follow(self, &places, &[]);
        self.settle(&[]);
    }
}

/// What each scene is found by. Scenes with the same name are counted.
fn keys(scenes: &[PageScene]) -> Vec<String> {
    let key = |(i, scene): (usize, &PageScene)| {
        let same = scenes[..i].iter().filter(|other| other.name == scene.name).count();
        let number = if same == 0 { String::new() } else { format!("#{}", same + 1) };
        format!("{SCENE}{}{number}", scene.name)
    };
    scenes.iter().enumerate().map(key).collect()
}
