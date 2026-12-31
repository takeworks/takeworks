# Architecture

## Today

The desktop app is one Rust process: window, local web server, MCP, and the work on every video. It starts other programs for single jobs and none of them stays open: agents, ffmpeg, whisper, the recorder, the free voices. Only the one that records the screen (`assets/mac/record-screen.swift`) stays open, with its bar, for as long as it records; it ends when the app does and keeps the file.

## Layout

```text
apps/
  desktop/               Window, startup, local web server, MCP
  ui/                    React interface
crates/
  takeworks-agent/       Runs the coding agents on this machine: their models, signing in, and their work
  takeworks-beat/        Finds the tempo, beats, accents and drops of a song so video cuts can land on them
  takeworks-clips/       Turns the best parts of a long video of somebody talking into vertical videos
  takeworks-cut/         Decides where to cut filmed or recorded speech, and when every word is heard afterwards
  takeworks-faces/       Finds the faces in a video, on every system
  takeworks-frames/      Photographs and records a video page with the Edge or Chrome that is already on the computer
  takeworks-helper/      The small program agents start to ask the app for a photo or a tool
  takeworks-library/     What the user keeps between videos: projects, skills, music and footage
  takeworks-media/       Prepares photos and footage for a video, fits a filmed cut into another frame, and writes the package for other editors
  takeworks-narration/   Records the sentences of a video: the voices, their installs, and choosing the clearest take
  takeworks-page/        What the app writes into a video's page: hand edits, captions and whole looks
  takeworks-pipeline/    Makes videos and skills: decides what comes next and lets the agents and tools do it
  takeworks-programs/    Runs other programs with a clean environment, and stops them together with what they started
  takeworks-prompts/     What the agents are told when they write a narration and when they draw
  takeworks-settings/    The choices the user makes once: agent, models, spending limit and language
  takeworks-sound/       Builds the voice track of a video, writes and mixes its music and effects, and measures songs
  takeworks-sources/     Finds what a video is based on: web pages, YouTube videos, citations and satellite pictures
  takeworks-speech/      Hears what is said in a recording, with tinyasr or whisper.cpp
  takeworks-text/        Draws the words that lie on the picture of a video
  takeworks-timeline/    The clips, photos and sounds of a video that is edited by hand, and every change to them
  takeworks-video/       One video: its file on disk, its frame, language, length and title, and where the MP4 goes
  takeworks-voice/       The free voices that run on this computer: Kokoro for English and VieNeu for Vietnamese
assets/                  Scripts, fonts, kits and sounds that videos are made with
skills/                  Built-in skills. The code calls a skill a `Template`
vendor/                  Code of others that needed a change
docs/
```

## Rules

1. Dependencies point down: `desktop → pipeline → prompts, agent, narration, sources, media, page → video → library`. A lower crate never knows about a higher one.
2. Rules about videos live in `pipeline`, not in HTTP handlers or in the UI.
3. Anything that starts another program (ffmpeg, whisper, an agent) sits behind one module per program.
4. Agent tools are thin: check the input, call a crate, return JSON.
5. A file that needs a table of contents should be split.

## Names on disk

Renaming a field in `app.json` or in the API breaks saved videos and the UI. Keep old names readable through `#[serde(alias = "...")]` until old projects are migrated.

The same goes for files in the folder of a video and in the user's library: old pages and old agent sessions know their names.
