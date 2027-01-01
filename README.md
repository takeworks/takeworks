<p align="center">
  <img src="docs/images/icon.png" width="96" alt="TakeWorks icon">
</p>

<h1 align="center">TakeWorks</h1>

<p align="center">
  Type a sentence, get a finished video, on your own computer.
</p>

<p align="center">
  <a href="https://takeworks.app">Website</a> ·
  <a href="https://takeworks.app/link/discord">Discord</a> ·
  <a href="https://takeworks.app/download">Download</a> ·
  <a href="#make-your-first-video">First video</a> ·
  <a href="#build-from-source">Build from source</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-f97316" alt="License: AGPL-3.0"></a>
  <img src="https://img.shields.io/badge/macOS-Apple%20chip-444" alt="macOS on Apple chips">
  <img src="https://img.shields.io/badge/Windows-64--bit-444" alt="64-bit Windows">
  <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20React-444" alt="Built with Rust and React">
</p>

<p align="center">
  <a href="https://macgrove.app/apps/takeworks"><img src="https://macgrove.app/badge/takeworks.svg" alt="Listed on MacGrove" width="256" height="58"></a>
</p>

![TakeWorks: type a sentence, get a video](docs/images/banner.webp)

An agent finds sources, writes the script, records the voice, draws every scene and mixes the sound. You change things by chatting, or by hand in the Studio. The result is an MP4 on your disk.

**[Download it for Mac or Windows](https://takeworks.app/download)**. It is a free beta. The Windows installer is not signed yet, so Windows shows a warning.

> [!NOTE]
> **Looking for shorts-kit?** This repository was shorts-kit, a Remotion kit for coding agents, until version 2.2.0. It is still here, under the MIT license, on the [`shortskit-legacy`](https://github.com/takeworks/takeworks/tree/shortskit-legacy) branch: `git clone -b shortskit-legacy https://github.com/takeworks/takeworks.git shorts-kit`. TakeWorks is a new app and does not open shorts-kit projects.

## Made with TakeWorks

![Three short videos: an octopus with three hearts, a tulip bulb under the soil, and a flight to a small island](docs/images/demo.webp)

Each of these started as one or two sentences. The agent drew them in code. The satellite pictures are NASA Blue Marble and [EOxCloudless](https://cloudless.eox.at) 2016 by EOX IT Services GmbH, CC BY 4.0 (contains modified Copernicus Sentinel data 2016).

## Features

### Chat to make it

Say what you want and watch the steps as they happen. Ask for changes in plain words, or pause the preview and comment on one spot, one area or a stretch of time.

![A chat on the left, the finished video on the right](docs/images/chat.webp)

### Studio for the details

Press <kbd>Tab</kbd> to switch. You get scenes, narration, sound effects and music on a timeline. Move, resize, recolor or retype anything on the picture. Lock a scene to keep it as it is.

No agent is needed here. Add your clips, photos and music to a new video, then cut, layer, add text, keyframes, speed changes and transitions, and export.

![The Studio with a preview, a list of scenes and a timeline](docs/images/studio.webp)

### Skills you can call with `#`

A skill teaches the agent one thing: a way of telling, a visual style, a caption look, or a rule such as SafeZone. Start from the built-in ones, make your own, or save one from a video you like. [How a skill is built](docs/skills.md).

![The skill library](docs/images/skills.webp)

### And also

- **Your own agent.** Use a signed-in CLI, OpenRouter with a per-video spending limit, or [your own Chat Completions endpoint](docs/agents.md).
- **Free voices.** English and Vietnamese voices that run on your computer. ElevenLabs works too, with your key.
- **Screen recording.** Record a window or the whole screen and edit it on the same timeline. macOS 14 or later.
- **Your own voice.** Drop in a recording, and the video is built around it. Recordings are heard as Vietnamese for now.
- **Your footage.** Cut a long video down to the part that matters, from a file or a link, or build around your own clips, photos and music. Link a folder and name it with `@`: the agent looks through it and picks. The files stay where they are, the app only reads them, and each video says which of them it used.
- **Real maps.** A satellite globe that flies from space down to an island.
- **Music that fits.** A composer writes a track in the mood of each video.
- **Any shape.** 9:16, 16:9, 9:18, 18:9, 1:1, 4:5, 3:4 and 4:3. Make another shape of a finished video in one step.
- **Projects** keep a style, a voice and footage for one channel or client.
- **Export** as MP4, or as a package for Premiere, Final Cut and CapCut.
- **MCP.** Plug in your own tools or [control Studio from an MCP client](docs/studio-mcp.md) on your computer.

![A library of videos made with TakeWorks](docs/images/library.webp)

## What you need

| | |
|---|---|
| **Computer** | A Mac with an Apple chip and macOS 13.4 or later, or 64-bit Windows |
| **An agent** | Codex CLI, Claude Code CLI, Antigravity CLI, Grok Build CLI, Cursor CLI, OpenRouter or a compatible API key. Optional for manual editing |
| **Disk space** | 1.6 GB for the model that checks the speech, 348 MB for the English voice, 550 MB for the Vietnamese one. You download them from the app, once |

On a computer without a fast graphics chip, checking the Vietnamese voice is slow: several minutes for a short video.

## Make your first video

1. [Install TakeWorks](https://takeworks.app/download), then open it and pick your agent. The app tells you if it still has to be installed or signed in.
2. Press **Install** next to a voice.
3. Type an idea, such as `Why cats push things off tables`, and press **Start**.
4. Watch the result, then ask for changes: `make the captions bigger`, `shorter ending`.
5. Press **Export MP4** and choose where to save the MP4.

To set the look, add a skill: `#Chalkboard why the sky is blue`. To cut a video, paste its link and say which part you want. Only post videos you have the right to use.

## Build from source

You need [Rust](https://rustup.rs), [Bun](https://bun.sh) and `ffmpeg`.

```sh
git clone https://github.com/takeworks/takeworks.git && cd takeworks
cd apps/ui && bun install && bun run build && cd ../..
cargo build --workspace && cargo run -p takeworks
```

Run the tests with `cargo test --workspace`. To make an installer, see [docs/packaging.md](docs/packaging.md) for macOS and [docs/packaging-windows.md](docs/packaging-windows.md) for Windows.

## Where things are

| Folder | What it holds |
|---|---|
| [`apps/desktop`](apps/desktop) | The app: window, local web server, MCP |
| [`apps/ui`](apps/ui) | The interface, in React |
| [`crates`](crates) | One Rust library per job: agents, sources, frames, sound, media, library, settings |
| [`skills`](skills) | Built-in skills, one folder each. [How to write one](docs/skills.md) |
| [`assets`](assets) | Fonts, page scripts, drawing kits and sounds |

[docs/architecture.md](docs/architecture.md) explains how they fit together. Pages move with our own small library, [`motion.js`](assets/page/motion.js).

## Contributing

The [changelog](https://takeworks.app/changelog) lists what is new in each version. Read [CONTRIBUTING.md](CONTRIBUTING.md) before you send a change, and [SECURITY.md](SECURITY.md) to report a security problem. Questions and ideas are welcome on [Discord](https://takeworks.app/link/discord).

## Privacy

Videos, projects and settings stay on your computer. What you ask for goes to the agent you chose, and web research goes to the sites it reads. You need no account, only to share a skill. While it is open, the app gets the list of shared skills from account.takeworks.app every hour, and sends nothing about you with it. Once an hour, while you use it or it makes a video, it tells takeworks.app its version and whether this is a Mac or a PC, so the developer can see how many people use it. The site also sees when and from roughly which city that comes, and only keeps totals. You can turn this off on the first screen or under Settings, About. It asks GitHub whether there is a newer version.

## Star history

<a href="https://star-history.com/#takeworks/takeworks&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=takeworks/takeworks&type=Date&theme=dark">
    <img src="https://api.star-history.com/svg?repos=takeworks/takeworks&type=Date" alt="A chart of the GitHub stars of TakeWorks over time" width="640">
  </picture>
</a>

## License

The code is licensed under the [GNU Affero General Public License v3.0](LICENSE). You can use, change, share and sell it. If you share a modified version, or let people use one over a network, you must offer them its source under the same license.

The TakeWorks name and logo are not covered: see [TRADEMARK.md](TRADEMARK.md). Fonts, sounds, pictures and other people's code keep their own licenses: see [THIRD_PARTY.md](THIRD_PARTY.md).
