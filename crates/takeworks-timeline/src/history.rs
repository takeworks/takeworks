//! Undo and redo.

use serde::{Deserialize, Serialize};

use crate::{Item, Timeline, WordFixes};

/// Steps that are kept.
const MOST: usize = 100;
/// Items in all of them together, so that a long video with captions does not become slow to save.
const MOST_ITEMS: usize = 30_000;
/// Steps that are kept however many items they have.
const LEAST: usize = 20;

/// The items from before each change, to go back to. Files are not in it: they stay.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    /// Before each change, oldest first.
    undo: Vec<Vec<Item>>,
    /// After each change that was taken back, the one to do first last.
    redo: Vec<Vec<Item>>,
    /// Word corrections from before each change, parallel to `undo` (empty in older files).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    undo_fixes: Vec<WordFixes>,
    /// Word corrections after each undone change, parallel to `redo`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    redo_fixes: Vec<WordFixes>,
}

impl History {
    /// A change was made. `before`: the items from before it.
    pub fn keep(&mut self, before: Vec<Item>) {
        self.keep_all(before, WordFixes::new());
    }

    /// A change was made. `before`: the items from before it, `fixes`: the word corrections from before it.
    pub fn keep_all(&mut self, before: Vec<Item>, fixes: WordFixes) {
        self.redo.clear();
        self.redo_fixes.clear();
        if !fixes.is_empty() || !self.undo_fixes.is_empty() {
            while self.undo_fixes.len() < self.undo.len() {
                self.undo_fixes.push(WordFixes::new());
            }
            self.undo_fixes.push(fixes);
        }
        self.undo.push(before);
        let extra = self.undo.len().saturating_sub(MOST);
        self.undo.drain(..extra);
        if !self.undo_fixes.is_empty() {
            let extra_fixes = self.undo_fixes.len().saturating_sub(self.undo.len());
            self.undo_fixes.drain(..extra_fixes);
        }
        let mut count: usize = self.undo.iter().map(Vec::len).sum();
        while count > MOST_ITEMS && self.undo.len() > LEAST {
            count -= self.undo.remove(0).len();
            if self.undo_fixes.len() > self.undo.len() {
                self.undo_fixes.remove(0);
            }
        }
    }

    /// Takes the last change back. False: there is none.
    pub fn undo(&mut self, timeline: &mut Timeline) -> bool {
        exchange(&mut self.undo, &mut self.redo, &mut self.undo_fixes, &mut self.redo_fixes, timeline)
    }

    /// Makes the change again that was taken back last. False: there is none.
    pub fn redo(&mut self, timeline: &mut Timeline) -> bool {
        exchange(&mut self.redo, &mut self.undo, &mut self.redo_fixes, &mut self.undo_fixes, timeline)
    }

    /// Every list of items in it.
    pub(crate) fn lists_mut(&mut self) -> impl Iterator<Item = &mut Vec<Item>> {
        self.undo.iter_mut().chain(&mut self.redo)
    }

    /// How many changes can be taken back, and made again.
    pub fn counts(&self) -> (usize, usize) {
        (self.undo.len(), self.redo.len())
    }
}

fn exchange(
    from: &mut Vec<Vec<Item>>,
    to: &mut Vec<Vec<Item>>,
    from_fixes: &mut Vec<WordFixes>,
    to_fixes: &mut Vec<WordFixes>,
    timeline: &mut Timeline,
) -> bool {
    let Some(items) = from.pop() else { return false };
    to.push(std::mem::replace(&mut timeline.items, items));
    let fixes = from_fixes.pop().unwrap_or_default();
    if !fixes.is_empty() || !timeline.fixes.is_empty() || !to_fixes.is_empty() {
        while to_fixes.len() + 1 < to.len() {
            to_fixes.push(WordFixes::new());
        }
        to_fixes.push(std::mem::replace(&mut timeline.fixes, fixes));
    }
    // a file may have turned out shorter since then
    for item in &mut timeline.items {
        if let Some(media) = timeline.media.iter().find(|media| media.id == item.media) {
            item.keep_within(media);
        }
    }
    // and an older version may have made this step
    timeline.settle(&[]);
    timeline.revision += 1;
    true
}
