//! What each kind of composed music is made of. Only data: change, add or remove a mood here.
//!
//! A video without a mood, or with one that is no longer in the list, gets one by its seed. So when
//! the list gets shorter or longer, such a video may get other music the next time it is mixed.

/// The steps of a scale, in half tones above its first note.
type Scale = [i32; 7];

const MAJOR: Scale = [0, 2, 4, 5, 7, 9, 11];
const MINOR: Scale = [0, 2, 3, 5, 7, 8, 10];
const DORIAN: Scale = [0, 2, 3, 5, 7, 9, 10];

/// The sound of a single note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Instrument {
    Keys,
    Bell,
    Marimba,
    Guitar,
    Strings,
    Pluck,
}
use Instrument::{Bell, Guitar, Keys, Marimba, Pluck, Strings};

/// Drums and bass. The drums have 16 steps in a bar, and every character but a dot is a hit.
#[derive(Debug)]
pub(crate) struct Rhythm {
    pub kick: &'static str,
    /// `s` for a snare, `r` for a rim.
    pub snare: &'static str,
    pub hat: &'static str,
    /// The beats of a bar on which the bass plays.
    pub bass: &'static [f64],
    /// How many beats a bass note lasts.
    pub bass_length: f64,
}

const NONE: Rhythm = Rhythm { kick: "", snare: "", hat: "", bass: &[0.0], bass_length: 3.6 };
const PULSE: Rhythm = Rhythm {
    kick: "x.......x.......",
    snare: "",
    hat: "..x...x...x...x.",
    bass: &[0.0, 1.0, 2.0, 3.0],
    bass_length: 0.9,
};
const LIGHT: Rhythm = Rhythm {
    kick: "x.........x.....",
    snare: "....r.......r...",
    hat: "..x...x...x...x.",
    bass: &[0.0, 2.5],
    bass_length: 0.9,
};
const SOFT: Rhythm = Rhythm {
    kick: "x.......x.......",
    snare: "....r.......r...",
    hat: "x...x...x...x...",
    bass: &[0.0],
    bass_length: 3.6,
};
const LOFI: Rhythm = Rhythm {
    kick: "x......x..x.....",
    snare: "....s.......s...",
    hat: "x.x.x.x.x.x.x.xx",
    bass: &[0.0, 2.5],
    bass_length: 0.9,
};
const POP: Rhythm = Rhythm {
    kick: "x...x...x...x...",
    snare: "....s.......s...",
    hat: "..x...x...x...x.",
    bass: &[0.0, 1.0, 2.0, 3.0],
    bass_length: 0.9,
};
const BIG: Rhythm = Rhythm {
    kick: "x.....x.x.......",
    snare: "........s.......",
    hat: "x...x...x...x...",
    bass: &[0.0, 2.5],
    bass_length: 0.9,
};

#[derive(Debug)]
pub(crate) struct Mood {
    /// As it is saved in a video.
    pub name: &'static str,
    /// Slowest and fastest, in beats a minute.
    pub tempo: (f64, f64),
    pub scale: Scale,
    /// Four chords each, as steps of the scale.
    pub roads: &'static [[i32; 4]],
    pub leads: &'static [Instrument],
    pub rhythm: Rhythm,
    /// How full of notes the melody is, 0 to 1.
    pub busy: f64,
    /// How loud the long chords are, 0 to 1.
    pub chords: f64,
    /// Chords get a fourth note.
    pub has_sevenths: bool,
    /// How late every second step is, as a part of the step.
    pub swing: f64,
}

/// The order matters: a video without a mood picks by its number.
pub(crate) const MOODS: &[Mood] = &[
    Mood {
        name: "warm",
        tempo: (76.0, 92.0),
        scale: MAJOR,
        roads: &[[0, 4, 5, 3], [0, 5, 3, 4], [3, 0, 4, 5], [0, 2, 3, 4]],
        leads: &[Keys, Guitar],
        rhythm: SOFT,
        busy: 0.5,
        chords: 0.5,
        has_sevenths: true,
        swing: 0.0,
    },
    Mood {
        name: "bright",
        tempo: (104.0, 122.0),
        scale: MAJOR,
        roads: &[[0, 3, 5, 4], [0, 4, 1, 3], [3, 4, 0, 5], [0, 5, 1, 4]],
        leads: &[Pluck, Marimba],
        rhythm: POP,
        busy: 0.72,
        chords: 0.35,
        has_sevenths: false,
        swing: 0.0,
    },
    Mood {
        name: "curious",
        tempo: (92.0, 108.0),
        scale: DORIAN,
        roads: &[[0, 3, 0, 4], [0, 6, 3, 0], [0, 1, 3, 4], [3, 0, 6, 0]],
        leads: &[Marimba, Pluck, Bell],
        rhythm: LIGHT,
        busy: 0.6,
        chords: 0.3,
        has_sevenths: false,
        swing: 0.0,
    },
    Mood {
        name: "calm",
        tempo: (62.0, 74.0),
        scale: MAJOR,
        roads: &[[0, 3, 0, 4], [3, 0, 5, 4], [0, 2, 5, 3], [5, 3, 0, 4]],
        leads: &[Bell, Keys],
        rhythm: NONE,
        busy: 0.35,
        chords: 0.75,
        has_sevenths: true,
        swing: 0.0,
    },
    Mood {
        name: "mystery",
        tempo: (70.0, 84.0),
        scale: MINOR,
        roads: &[[0, 5, 0, 6], [0, 3, 5, 4], [0, 1, 0, 5], [5, 0, 3, 0]],
        leads: &[Bell, Keys],
        rhythm: PULSE,
        busy: 0.35,
        chords: 0.65,
        has_sevenths: false,
        swing: 0.0,
    },
    Mood {
        name: "tense",
        tempo: (96.0, 112.0),
        scale: MINOR,
        roads: &[[0, 0, 5, 4], [0, 5, 3, 4], [0, 6, 5, 6], [0, 3, 0, 4]],
        leads: &[Pluck, Strings],
        rhythm: PULSE,
        busy: 0.8,
        chords: 0.45,
        has_sevenths: false,
        swing: 0.0,
    },
    Mood {
        name: "epic",
        tempo: (84.0, 98.0),
        scale: MINOR,
        roads: &[[0, 5, 2, 6], [5, 6, 0, 0], [0, 3, 5, 6], [0, 2, 5, 6]],
        leads: &[Strings, Keys],
        rhythm: BIG,
        busy: 0.6,
        chords: 0.6,
        has_sevenths: false,
        swing: 0.0,
    },
    Mood {
        name: "groove",
        tempo: (82.0, 96.0),
        scale: DORIAN,
        roads: &[[0, 3, 0, 3], [1, 4, 0, 5], [0, 5, 1, 4], [3, 2, 1, 0]],
        leads: &[Keys, Guitar],
        rhythm: LOFI,
        busy: 0.5,
        chords: 0.4,
        has_sevenths: true,
        swing: 0.16,
    },
];

impl Mood {
    /// The mood with this name, or one that the seed picks.
    pub fn find(name: Option<&str>, seed: u64) -> &'static Self {
        let by_seed = || &MOODS[(seed % MOODS.len() as u64) as usize];
        MOODS.iter().find(|mood| Some(mood.name) == name).unwrap_or_else(by_seed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mood_can_be_played() {
        for (i, mood) in MOODS.iter().enumerate() {
            assert!(MOODS[..i].iter().all(|other| other.name != mood.name), "{} is there twice", mood.name);
            assert!(!mood.roads.is_empty() && !mood.leads.is_empty() && mood.tempo.0 > 20.0, "{}", mood.name);
            assert!(mood.roads.iter().flatten().all(|step| (0..7).contains(step)), "{}", mood.name);
            for line in [mood.rhythm.kick, mood.rhythm.snare, mood.rhythm.hat] {
                assert!(line.is_empty() || line.len() == 16, "{}", mood.name);
            }
        }
        assert_eq!(Mood::find(Some("epic"), 0).name, "epic");
        assert_eq!(Mood::find(Some("gone"), 9).name, "bright");
        assert_eq!(Mood::find(None, 7).name, "groove");
    }
}
