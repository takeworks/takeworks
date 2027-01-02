//! Stretches of prepared clips and photos as one film, picture by picture.

use std::{
    collections::HashSet,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU32, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use takeworks_programs::{Error as ProgramError, Run, Stop, arguments};

use crate::{
    Dress, Error, Result, Size,
    cache::{self, CacheLimits, RenderStats},
    moves::{self, Pose},
    redact::{BlurBox, face_blur_filter},
    remove_folder,
    whole::{COLOURS, TAGS, count_pictures},
};

/// Pictures in one part. Parts are drawn next to each other, and show how far the work is.
const PART: u32 = 600;
/// The longest graph that is said in the command itself, in letters.
const LONG: usize = 8000;
/// Parts at once. Each one uses two threads.
const AT_ONCE: usize = 3;

/// A stretch of a clip, or a photo for some time.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    /// The prepared clip or photo.
    pub file: PathBuf,
    /// First picture of the file, counted at its speed. 0 for a photo. Before `since` that one stands still.
    pub from: i64,
    /// The first picture of the file that may be seen.
    pub since: u32,
    /// How fast it is played, in hundredths: 100 is as it was recorded.
    pub speed: u32,
    /// How many pictures.
    pub length: u32,
    /// The picture after the last one that moves. From there on the one before it stays.
    pub until: Option<u32>,
    /// Whether it fills the frame. Otherwise all of it is seen.
    pub fills: bool,
    /// What is done to its picture, and what lies behind it.
    pub dress: Dress,
    /// Where it is at each of its pictures, when it is moved in the frame.
    pub poses: Vec<Pose>,
    /// What comes in over it.
    pub change: Option<Box<Change>>,
    /// Face blur boxes active on this shot, in shot-local frames and source-file pixels.
    pub blurs: Vec<BlurBox>,
}

/// Another shot that comes in while the first one goes.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// It is as long as the first one, and lies over it.
    pub next: Shot,
    /// Where the whole frame of the first one is at each picture, and that of this one.
    pub ways: [Vec<Pose>; 2],
}

/// A picture that lies over the film for some time, with clear parts where the film is seen.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    /// A PNG, as large as it is seen, or a file of the user.
    pub file: PathBuf,
    /// Where its left side is in the frame. It may reach out of it.
    pub x: i32,
    /// Where its upper side is.
    pub y: i32,
    /// The first picture of the film that has it.
    pub from: u32,
    /// The picture after the last one that has it.
    pub until: u32,
    /// Its size in pixels.
    pub size: Size,
    /// Where it is at each of its pictures, when it moves. Then `x` and `y` do not count.
    pub poses: Vec<Pose>,
    /// For a photo or a clip of the user. Then its place is only in `poses`, and `size` does not count.
    pub picture: Option<LayerPicture>,
    /// Face blur boxes active on this layer picture, in layer-local frames and source-file pixels.
    pub blurs: Vec<BlurBox>,
}

/// How a photo or a clip lies over a film.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayerPicture {
    /// The first picture of a clip, counted at its speed. `None` for a photo.
    pub first: Option<u32>,
    /// How fast it is played, as for a [`Shot`].
    pub speed: u32,
    /// Whether it fills a frame of its own. Otherwise all of it is seen.
    pub fills: bool,
    /// Whether it has clear parts.
    pub is_clear: bool,
    /// What is done to it. There is nothing behind it.
    pub dress: Dress,
}

/// What to draw.
#[derive(Debug)]
pub struct Film<'a> {
    /// The stretches, in order.
    pub shots: &'a [Shot],
    /// What lies over them, the one on top last.
    pub layers: &'a [Layer],
    /// The frame.
    pub size: Size,
    /// A folder for the parts. It is emptied first and removed at the end.
    pub work: &'a Path,
}

impl Shot {
    /// What `ffmpeg` does with it. A file that is a picture short holds its last one.
    /// `name` is for the names it needs in the graph.
    fn filter(&self, frame: Size, name: &str) -> String {
        let (first, wait) = self.first();
        let (dress, tint, is_laid) = (&self.dress, self.dress.tint(), self.dress.is_laid(self.fills, &self.poses));
        let sharp = dress.sharp(self.fills, &self.poses, frame);
        let (size, poses) = match &sharp {
            Some((size, poses)) => (*size, poses),
            None if is_laid => (dress.seen(self.fills, &self.poses, frame), &self.poses),
            None => (frame, &self.poses),
        };
        let Size { width, height } = size;
        let shape = if self.fills {
            format!("increase:out_color_matrix=bt709:out_range=tv,crop={width}:{height}{tint}")
        } else if is_laid || sharp.is_some() {
            format!("disable:out_color_matrix=bt709:out_range=tv{tint}")
        } else {
            // black stays black, whatever happens to the colours
            let around = format!("pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:black");
            format!("decrease:force_divisible_by=2:out_color_matrix=bt709:out_range=tv{tint},{around}")
        };
        let held = self.until.map(|until| format!(",trim=end_frame={}", until.saturating_sub(first).max(1)));
        let held = held.unwrap_or_default();
        let placed = if is_laid { dress.lay(size, poses, frame, name) } else { moves::film_of(poses, size, frame) };
        let early = if wait > 0 { format!("start={wait}:start_mode=clone:") } else { String::new() };
        if self.blurs.is_empty() {
            format!(
                "{}scale={width}:{height}:force_original_aspect_ratio={shape},format=yuv420p,setsar=1,{}{held},tpad={early}stop=-1:stop_mode=clone{placed},{TAGS}",
                dress.cut(),
                timed(first, self.speed)
            )
        } else {
            let blur = face_blur_filter(&self.blurs, &format!("{name}fb"));
            format!(
                "{}{held},tpad={early}stop=-1:stop_mode=clone,format=yuv420p,{blur},{}scale={width}:{height}:force_original_aspect_ratio={shape},format=yuv420p,setsar=1{placed},{TAGS}",
                timed(first, self.speed),
                dress.cut()
            )
        }
    }

    /// The picture of the file it starts with, and how long that one stands still before it goes on.
    fn first(&self) -> (u32, u32) {
        let whole = |number: i64| u32::try_from(number.max(0)).unwrap_or(u32::MAX);
        let since = i64::from(self.since);
        (whole(self.from.max(since)), whole(since - self.from))
    }

    fn input(&self) -> Vec<std::ffi::OsString> {
        input(&self.file, in_file(self.first().0, self.speed))
    }

    fn collect_inputs<'a>(&'a self, out: &mut Vec<&'a Path>) {
        out.push(self.file.as_path());
        if let Some(change) = &self.change {
            change.next.collect_inputs(out);
        }
    }

    /// The inputs and the filter for all that is seen of it, with these layers.
    fn seen(&self, layers: &[Layer], frame: Size, last: &str) -> Vec<std::ffi::OsString> {
        let mut words = self.input();
        let Some(change) = &self.change else {
            words.extend(pictured(&self.filter(frame, "own"), layers, frame, last));
            return words;
        };
        let (next, [ours, theirs]) = (&change.next, &change.ways);
        words.extend(next.input());
        let mut graph = format!("[0:v]{}{}[first]", self.filter(frame, "a"), moves::film(ours, frame));
        let _ = write!(
            graph,
            ";[1:v]{},format=yuva444p{}[second];[first][second]overlay=0:0:format=yuv420[film0]",
            next.filter(frame, "b"),
            moves::clear(theirs, frame, frame, "c")
        );
        words.extend(over(graph, 2, layers, frame, last));
        words
    }

    /// A stretch of it, also one that begins before it or ends after it. There it goes on in its file, at the place it has
    /// at its own end.
    #[must_use]
    pub fn piece(&self, start: i64, length: u32) -> Self {
        let is_photo = self.file.extension().is_some_and(|kind| kind == "jpg");
        let from = self.until.map_or(self.from + start, |until| (self.from + start).min(i64::from(until) - 1));
        let ways = |poses: &[Pose]| {
            let last = poses.len().min(self.length as usize).saturating_sub(1);
            let at = |picture: i64| poses.get(usize::try_from(picture).unwrap_or(0).min(last)).copied();
            let mut part = (start..start + i64::from(length)).filter_map(at).collect();
            keep_way(&mut part, poses);
            part
        };
        let change = self.change.as_ref().map(|change| {
            let next = change.next.piece(start, length);
            Box::new(Change { next, ways: change.ways.each_ref().map(|poses| ways(poses)) })
        });
        let blurs: Vec<BlurBox> = self.blurs.iter().filter_map(|b| b.slice(start, length)).collect();
        Self { from: if is_photo { 0 } else { from }, length, poses: ways(&self.poses), change, blurs, ..self.clone() }
    }

    /// Writes its first picture as a small JPEG, with these layers over it as they are at this picture of the film.
    pub fn draw_first(&self, size: Size, (layers, picture): (&[Layer], u32), target: &Path, stop: &Stop) -> Result<()> {
        // a JPEG is always read with the older matrix
        let colours = "in_color_matrix=bt709:out_color_matrix=bt601:out_range=pc";
        let layers: Vec<Layer> = layers.iter().map(|layer| layer.part(picture, picture + 1)).collect();
        let mut words = self.seen(&layers, size, &format!("scale=-2:480:{colours}"));
        words.extend(arguments!["-frames:v", "1", "-q:v", "3", "-update", "1", target]);
        Ok(Run::ffmpeg(words).patience(Duration::from_secs(60)).wait(stop).map(drop)?)
    }
}

/// The picture of a file that is shown as this one at a speed.
fn in_file(played: u32, speed: u32) -> u32 {
    u32::try_from(u64::from(played) * u64::from(speed) / 100).unwrap_or(u32::MAX)
}

/// Gives the pictures of a file their time, when it is read from the one that is shown as `from`. Of those that belong
/// to one moment the last is seen, and one that has no follower yet stays, so every picture is the one of [`in_file`].
pub(crate) fn timed(from: u32, speed: u32) -> String {
    if speed == 100 {
        return "settb=1/30,setpts=N,fps=30".to_owned();
    }
    let first = in_file(from, speed);
    format!("settb=1/30,setpts='max(ceil((N+{first})*100/{speed})-{from},0)',fps=30")
}

/// Reads a file from this picture on.
fn input(file: &Path, from: u32) -> Vec<std::ffi::OsString> {
    // a bit before the picture, so that rounding never skips it
    let second = (f64::from(from) - 0.25) / 30.0;
    let mut words = if from == 0 { Vec::new() } else { arguments!["-ss", format!("{second:.5}")] };
    words.extend(arguments!["-i", file]);
    words
}

impl Layer {
    /// What is seen of it between two pictures of the film, counted from the first of them.
    fn part(&self, start: u32, end: u32) -> Self {
        let (from, until) = (self.from.max(start), self.until.min(end));
        let mut layer = Self { from: from - start, until: until.max(from + 1) - start, ..self.clone() };
        if !self.poses.is_empty() {
            layer.poses = slice(&self.poses, from - self.from, layer.until - layer.from);
            keep_way(&mut layer.poses, &self.poses);
        }
        if let Some(first) = layer.picture.as_mut().and_then(|picture| picture.first.as_mut()) {
            *first += from - self.from;
        }
        if !self.blurs.is_empty() {
            layer.blurs = self
                .blurs
                .iter()
                .filter_map(|b| b.slice(i64::from(from - self.from), layer.until - layer.from))
                .collect();
        }
        layer
    }
}

/// Standing still is drawn in another way. A part of something that moves elsewhere must not look different, so it knows
/// of one more place, which is never drawn.
fn keep_way(part: &mut Vec<Pose>, all: &[Pose]) {
    if let Some(first) = moves::standing(part) {
        part.extend(all.iter().find(|pose| **pose != first).copied());
    }
}

fn slice(poses: &[Pose], from: u32, length: u32) -> Vec<Pose> {
    poses.iter().skip(from as usize).take(length as usize).copied().collect()
}

impl Film<'_> {
    /// Draws it and joins it with a sound. `hear` gets how much is done, from 0 to 1.
    pub fn draw(&self, sound: &Path, target: &Path, stop: &Stop, hear: &(dyn Fn(f64) + Sync)) -> Result<()> {
        self.draw_inner(sound, target, None, CacheLimits::default(), stop, hear).map(drop)
    }

    /// Draws it using a content-addressed part cache in `cache`, reusing unchanged parts across renders.
    pub fn draw_cached(
        &self,
        sound: &Path,
        target: &Path,
        cache: &Path,
        stop: &Stop,
        hear: &(dyn Fn(f64) + Sync),
    ) -> Result<RenderStats> {
        self.draw_inner(sound, target, Some(cache), CacheLimits::default(), stop, hear)
    }

    /// Same as [`Self::draw_cached`], with explicit pruning limits for the part cache.
    pub fn draw_cached_with_limits(
        &self,
        sound: &Path,
        target: &Path,
        cache: &Path,
        limits: CacheLimits,
        stop: &Stop,
        hear: &(dyn Fn(f64) + Sync),
    ) -> Result<RenderStats> {
        self.draw_inner(sound, target, Some(cache), limits, stop, hear)
    }

    fn draw_inner(
        &self,
        sound: &Path,
        target: &Path,
        cache_dir: Option<&Path>,
        limits: CacheLimits,
        stop: &Stop,
        hear: &(dyn Fn(f64) + Sync),
    ) -> Result<RenderStats> {
        remove_folder(self.work)?;
        fs::create_dir_all(self.work)?;
        if let Some(dir) = cache_dir {
            fs::create_dir_all(dir)?;
        }
        let parts = parts(self.shots);
        let total: u32 = parts.iter().map(|part| part.length).sum();
        let starts: Vec<u32> = parts
            .iter()
            .scan(0, |at, part| {
                *at += part.length;
                Some(*at - part.length)
            })
            .collect();
        let (next, done, cached_count, failed) =
            (AtomicUsize::new(0), AtomicU32::new(0), AtomicUsize::new(0), Mutex::new(None));
        let used_keys: Mutex<HashSet<String>> = Mutex::new(HashSet::new());
        thread::scope(|threads| {
            for _ in 0..AT_ONCE.min(parts.len()) {
                threads.spawn(|| {
                    while let Some((i, part)) = next_of(&parts, &next) {
                        let drawn = self.draw_part(part, i, starts[i], cache_dir, &used_keys, stop);
                        match drawn {
                            Ok(hit) => {
                                if hit {
                                    cached_count.fetch_add(1, Ordering::Relaxed);
                                }
                            }
                            Err(e) => {
                                next.store(parts.len(), Ordering::Relaxed);
                                failed.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert(e);
                                return;
                            }
                        }
                        let ready = done.fetch_add(part.length, Ordering::Relaxed) + part.length;
                        hear(f64::from(ready) / f64::from(total.max(1)));
                    }
                });
            }
        });
        if let Some(e) = failed.into_inner().unwrap_or_else(PoisonError::into_inner) {
            remove_folder(self.work)?;
            return Err(e);
        }
        let list = self.work.join("parts.txt");
        let names = (0..parts.len()).fold(String::new(), |mut list, i| {
            let _ = writeln!(list, "file '{i}.mp4'\nduration {:.6}", f64::from(parts[i].length) / 30.0);
            list
        });
        fs::write(&list, names)?;
        let film = self.work.join("film.mp4");
        let mut words =
            arguments!["-f", "concat", "-i", list, "-i", sound, "-map", "0:v", "-map", "1:a", "-c:v", "copy"];
        words.extend(arguments!["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", &film]);
        Run::ffmpeg(words).wait(stop)?;
        let found = count_pictures(&film, stop)?;
        if found != total {
            return Err(Error::WrongLength { scene: 1, found: found.into(), expected: total.into() });
        }
        fs::rename(film, target)?;
        remove_folder(self.work)?;
        if let Some(dir) = cache_dir {
            let keep = used_keys.into_inner().unwrap_or_else(PoisonError::into_inner);
            cache::prune(dir, &keep, limits);
        }
        let cached_parts = cached_count.load(Ordering::Relaxed);
        Ok(RenderStats { total_parts: parts.len(), cached_parts, rendered_parts: parts.len() - cached_parts })
    }

    /// `start`: its first picture in the film. Returns `true` when served from cache.
    fn draw_part(
        &self,
        part: &Shot,
        number: usize,
        start: u32,
        cache_dir: Option<&Path>,
        used_keys: &Mutex<HashSet<String>>,
        stop: &Stop,
    ) -> Result<bool> {
        let target = self.work.join(format!("{number}.mp4"));
        let end = start + part.length;
        let layers: Vec<Layer> = self
            .layers
            .iter()
            .filter(|layer| layer.from < end && layer.until > start)
            .map(|layer| layer.part(start, end))
            .collect();
        let mut words = part.seen(&layers, self.size, TAGS);
        words.extend(arguments!["-an", "-frames:v", part.length.to_string()]);
        // the same as for a page that is recorded
        words.extend(arguments!["-c:v", "libx264", "-preset", "fast", "-threads", "2", "-crf", "20"]);
        words.extend(COLOURS.map(Into::into));
        words.extend(arguments!["-video_track_timescale", "15360"]);

        let Some(cache_dir) = cache_dir else {
            words.push(target.into());
            let words = with_long_graph(words, &self.work.join(format!("{number}.txt")))?;
            run_part_ffmpeg(words, stop)?;
            return Ok(false);
        };

        let mut inputs: Vec<&Path> = Vec::new();
        part.collect_inputs(&mut inputs);
        inputs.extend(layers.iter().map(|layer| layer.file.as_path()));
        let key = cache::part_cache_key(self.size, part.length, &words, &inputs)?;
        used_keys.lock().unwrap_or_else(PoisonError::into_inner).insert(key.clone());

        let cached = cache_dir.join(format!("{key}.mp4"));
        if cached.is_file() && fs::metadata(&cached).is_ok_and(|meta| meta.len() > 0) {
            cache::touch(&cached);
            cache::link_or_copy(&cached, &target)?;
            return Ok(true);
        }

        let tmp = cache::atomic_temp_path(cache_dir, &key);
        words.push(tmp.clone().into());
        let words = with_long_graph(words, &self.work.join(format!("{number}.txt")))?;
        if let Err(e) = run_part_ffmpeg(words, stop) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        let found = match count_pictures(&tmp, stop) {
            Ok(found) => found,
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                return Err(e);
            }
        };
        if found != part.length {
            let _ = fs::remove_file(&tmp);
            return Err(Error::WrongLength { scene: number + 1, found: found.into(), expected: part.length.into() });
        }
        fs::rename(&tmp, &cached)?;
        cache::link_or_copy(&cached, &target)?;
        Ok(false)
    }
}

fn run_part_ffmpeg(words: Vec<std::ffi::OsString>, stop: &Stop) -> Result<()> {
    match Run::ffmpeg(words).patience(Duration::from_secs(1500)).wait(stop) {
        Err(ProgramError::Stopped) => Err(ProgramError::Stopped.into()),
        done => Ok(done.map(drop)?),
    }
}

/// Something that moves all the time makes a long formula, and Windows takes only 32,767 letters in one command. `ffmpeg`
/// reads such a graph from a file.
fn with_long_graph(mut words: Vec<std::ffi::OsString>, file: &Path) -> Result<Vec<std::ffi::OsString>> {
    for (option, from_file) in [("-vf", "-/vf"), ("-filter_complex", "-/filter_complex")] {
        let Some(place) = words.iter().position(|word| word == option) else { continue };
        let Some(graph) = words.get_mut(place + 1).filter(|graph| graph.len() > LONG) else { continue };
        fs::write(file, graph.to_string_lossy().as_bytes())?;
        *graph = file.into();
        words[place] = from_file.into();
    }
    Ok(words)
}

/// The inputs and the filter for a film with layers over it. `last`: what is done with the result.
fn pictured(film: &str, layers: &[Layer], frame: Size, last: &str) -> Vec<std::ffi::OsString> {
    if layers.is_empty() {
        return arguments!["-vf", format!("{film},{last}")];
    }
    over(format!("[0:v]{film}[film0]"), 1, layers, frame, last)
}

/// Lays these layers over what a graph calls `film0`. `inputs`: how many files it reads already.
fn over(mut graph: String, inputs: usize, layers: &[Layer], frame: Size, last: &str) -> Vec<std::ffi::OsString> {
    let mut words = Vec::new();
    for (i, layer) in layers.iter().enumerate() {
        let first = layer.picture.and_then(|picture| Some(in_file(picture.first?, picture.speed)));
        words.extend(input(&layer.file, first.unwrap_or(0)));
        let (file, input, Layer { x, y, from, .. }, last) = (i + inputs, i + 1, layer, layer.until - 1);
        if let Some(picture) = &layer.picture {
            let count = layer.until - from;
            let (graph_of, (x, y)) = picture.dress.over(
                picture,
                (&layer.poses, count),
                frame,
                (&format!("{file}:v"), &format!("layer{i}")),
                *from,
                &layer.blurs,
            );
            let _ = write!(
                graph,
                ";{graph_of};[film{i}][layer{i}]overlay=x={x}:y={y}:format=yuv420:enable='between(n,{from},{last})'[film{input}]"
            );
            continue;
        }
        if !layer.poses.is_empty() {
            let seen = &layer.poses[..layer.poses.len().min((layer.until - from) as usize)];
            let (moving, (x, y)) =
                moves::layer(seen, layer.size, frame, &format!("{file}:v"), &format!("layer{i}"), *from);
            let _ = write!(
                graph,
                ";{moving};[film{i}][layer{i}]overlay=x={x}:y={y}:format=yuv420:enable='between(n,{from},{last})'[film{input}]"
            );
            continue;
        }
        let _ = write!(
            graph,
            ";[{file}:v]scale=out_color_matrix=bt709:out_range=tv,format=yuva420p[layer{i}]\
             ;[film{i}][layer{i}]overlay=x={x}:y={y}:format=yuv420:enable='between(n,{from},{last})'[film{input}]"
        );
    }
    let _ = write!(graph, ";[film{}]{last}[seen]", layers.len());
    words.extend(arguments!["-filter_complex", graph, "-map", "[seen]"]);
    words
}

fn next_of<'a>(parts: &'a [Shot], next: &AtomicUsize) -> Option<(usize, &'a Shot)> {
    let i = next.fetch_add(1, Ordering::Relaxed);
    parts.get(i).map(|part| (i, part))
}

/// Long shots in pieces.
fn parts(shots: &[Shot]) -> Vec<Shot> {
    let mut parts = Vec::new();
    for shot in shots {
        let mut done = 0;
        while done < shot.length {
            let length = PART.min(shot.length - done);
            parts.push(shot.piece(i64::from(done), length));
            done += length;
        }
    }
    parts
}
