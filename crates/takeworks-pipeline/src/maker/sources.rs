//! Finds pages the narration can rest on, and says where each sentence comes from.

use std::{fs, path::PathBuf, sync::atomic::Ordering};

use serde_json::Value;
use takeworks_sources::{
    Source, Suggestions,
    citations::{self, Citation},
    encyclopedia, is_youtube, links, read_link, read_pages, search_question,
};
use takeworks_video::SourceLink;

use super::{Maker, Question, write_json};
use crate::{
    Error, Result,
    production::json_of,
    text::{counted, cut},
};

/// With fewer pages than this the web is searched as well.
const ENOUGH_FROM_TOOLS: usize = 4;
/// With this many pages the search ends.
const ENOUGH: usize = 5;
const MOST: usize = 10;

impl Maker {
    fn sources_file(&self) -> PathBuf {
        self.production.folder().join("sources.json")
    }

    /// The pages found so far, with their text.
    pub(super) fn read_sources(&self) -> Result<Vec<Source>> {
        match fs::read(self.sources_file()) {
            Ok(file) => Ok(serde_json::from_slice(&file).map_err(std::io::Error::other)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e.into()),
        }
    }

    pub(super) fn has_sources_file(&self) -> bool {
        self.sources_file().is_file()
    }

    fn keep_sources(&self, sources: &[Source]) -> Result<()> {
        write_json(&self.sources_file(), &sources)?;
        let links = sources.iter().map(|source| SourceLink {
            url: source.url.clone(),
            title: source.title.clone(),
            ..SourceLink::default()
        });
        self.production.change(|video| video.sources = links.collect());
        Ok(())
    }

    /// Finds pages. With `more`, looks up that one thing and adds it to what is there.
    pub(super) async fn find_sources(&self, more: Option<&str>) -> Result<()> {
        let video = self.video();
        let topic = more.map(str::to_owned).or(video.topic.filter(|topic| !topic.is_empty()));
        let topic = cut(&topic.unwrap_or_else(|| video.idea.clone()), 600);
        let mut sources = if more.is_some() { self.read_sources()? } else { Vec::new() };
        let before = sources.len();
        let steps = &self.shown_steps();

        // a link the user gave is the main source: nothing else is searched
        let links = links(more.unwrap_or(&video.idea));
        if !links.is_empty() {
            for link in links {
                if sources.iter().any(|known| known.url == link) {
                    continue;
                }
                let page = if is_youtube(&link) {
                    self.production.step("Reading the YouTube captions");
                    self.desk.reader.transcript(steps, &link).await?
                } else {
                    self.production.step("Reading your link");
                    read_link(&self.desk.web, &link).await?
                };
                // the same address may be written in two ways
                add(&mut sources, vec![page]);
            }
            self.keep_sources(&sources)?;
            self.production.change(|video| video.link = true);
            return Ok(());
        }

        self.production.step("Searching the web");
        add(&mut sources, self.sources_from_tools(&topic).await);
        if sources.len() - before < ENOUGH_FROM_TOOLS {
            add(&mut sources, self.search(&topic).await?);
        }
        if sources.len() == before {
            return Err(Error::NoSources);
        }
        self.keep_sources(&sources)
    }

    /// Lets an agent suggest pages, and reads them. Its memory is not trusted, only the pages.
    async fn search(&self, topic: &str) -> Result<Vec<Source>> {
        let question = Question { may_search: true, ..Question::short(240) };
        let (mut found, mut known, mut words) = (Vec::new(), Vec::new(), topic.to_owned());
        for _ in 0..2 {
            let answer = self.ask(question, &search_question(topic, &known)).await?;
            let suggestions = Suggestions::read(&answer, &known, &words);
            words.clone_from(&suggestions.words);
            known.extend(suggestions.pages.iter().map(|page| page.url.clone()));
            if !suggestions.pages.is_empty() {
                self.production.step(&format!("Reading {}", counted(suggestions.pages.len(), "page")));
            }
            add(&mut found, read_pages(&self.desk.web, suggestions).await);
            if found.len() >= ENOUGH {
                break;
            }
        }
        if found.len() < ENOUGH {
            add(&mut found, encyclopedia(&self.desk.web, &words).await);
        }
        found.truncate(MOST);
        Ok(found)
    }

    /// Finds where each sentence comes from. Nobody waits for it: without it the video is made as well.
    pub(super) fn cite(&self) {
        let is_needed = self.production.read(|video| {
            let known = known_citations(&video.citations);
            !video.sources.is_empty() && !citations::uncited(&video.script, &known).is_empty()
        });
        if !is_needed || self.production.is_citing.swap(true, Ordering::Relaxed) {
            return;
        }
        let maker = self.clone();
        tokio::spawn(async move {
            if let Err(e) = maker.find_citations().await {
                takeworks_video::diagnostic!("{}: no citations: {e}", maker.production.id());
            }
            maker.production.is_citing.store(false, Ordering::Relaxed);
            maker.production.change(|_| ());
        });
    }

    async fn find_citations(&self) -> Result<()> {
        let sources = self.read_sources()?;
        if sources.is_empty() {
            return Ok(());
        }
        let (script, known) = self.production.read(|video| (video.script.clone(), known_citations(&video.citations)));
        let answer = self.review("2-cite", &citations::question(&script, &known, &sources)).await?;
        let found = citations::read(&script, &known, &sources, &Value::Object(answer));
        self.production.change(|video| video.citations = found.iter().map(json_of).collect());
        Ok(())
    }
}

fn known_citations(saved: &[Value]) -> Vec<Citation> {
    saved.iter().filter_map(|citation| serde_json::from_value(citation.clone()).ok()).collect()
}

/// Adds the pages that are not there yet.
fn add(sources: &mut Vec<Source>, more: Vec<Source>) {
    for source in more {
        if !sources.iter().any(|known| known.url == source.url) {
            sources.push(source);
        }
    }
}
