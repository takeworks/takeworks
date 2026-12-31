//! Joins pieces of footage into one picture without sound.

use std::{collections::BTreeSet, fmt::Write, fs, path::PathBuf, time::Duration};

use takeworks_cut::{FPS, Part, Piece};
use takeworks_programs::{Run, Stop, arguments};

use crate::{Result, quick_h264};

/// Footage to join.
#[derive(Debug)]
pub struct Join<'a> {
    /// The downloaded parts, each with its picture.
    pub parts: Vec<(Part, PathBuf)>,
    /// What to show, in order.
    pub pieces: &'a [Piece],
    /// Seconds of the whole.
    pub duration: f64,
    /// A folder for files of this work.
    pub work: PathBuf,
}

impl Join<'_> {
    /// Writes a wide video of 1920x1080, which matches the sound picture by picture. Returns the file.
    pub fn write(&self, stop: &Stop) -> Result<PathBuf> {
        let used: BTreeSet<usize> =
            self.pieces.iter().map(|piece| piece.part).filter(|&part| part < self.parts.len()).collect();
        let graph = self.work.join("filter.txt");
        fs::write(&graph, self.graph(&used))?;
        let mut words = Vec::new();
        for &part in &used {
            words.extend(arguments!["-copyts", "-i", &self.parts[part].1]);
        }
        let (length, rate) = (self.duration.to_string(), FPS.to_string());
        words.extend(arguments!["-/filter_complex", graph, "-map", "[v]", "-t", length, "-r", rate, "-an"]);
        words.extend(quick_h264());
        let target = self.work.join("joined.mp4");
        words.extend(arguments!["-g", "10", "-bf", "0", "-pix_fmt", "yuv420p", "-movflags", "+faststart", &target]);
        Run::ffmpeg(words).patience(Duration::from_secs(900)).wait(stop)?;
        Ok(target)
    }

    fn graph(&self, used: &BTreeSet<usize>) -> String {
        let mut graph = String::new();
        for (input, &number) in used.iter().enumerate() {
            let part = self.parts[number].0;
            let (start, end) = (part.start - part.offset, part.end - part.offset);
            let pieces: Vec<&Piece> = self.pieces.iter().filter(|piece| piece.part == number).collect();
            let _ = write!(
                graph,
                "[{input}:v]trim={start}:{end},setpts=PTS-{start}/TB,fps={FPS}:start_time=0,scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2,setsar=1,split={}",
                pieces.len()
            );
            pieces.iter().for_each(|piece| graph += &format!("[s{}]", piece.at));
            for Piece { from, count, at, .. } in pieces {
                // the footage may end a little before the sound
                let _ = write!(
                    graph,
                    ";\n[s{at}]trim=start_frame={from}:end_frame={},setpts=PTS-STARTPTS,tpad=stop_mode=clone:stop=2,trim=end_frame={count},setpts=N/{FPS}/TB[m{at}]",
                    from + count
                );
            }
            graph += ";\n";
        }
        self.pieces.iter().for_each(|piece| graph += &format!("[m{}]", piece.at));
        let _ = write!(graph, "concat=n={}:v=1:a=0,tpad=stop_mode=clone:stop_duration=1[v]", self.pieces.len());
        graph
    }
}
