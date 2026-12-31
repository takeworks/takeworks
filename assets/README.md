# What videos are made with

| Folder | What it holds |
|---|---|
| `page` | Scripts and fonts copied next to the page of every video |
| `fonts` | Fonts only some captions, looks and the interface use |
| `preview` | Scripts the app adds to a page it shows: `editor.js` to click on the picture, `board.js` to show all scenes while they are drawn |
| `page-check.js` | Finds words that are cut off or covered. Both recorders run it |
| `page-footage.js` | Makes a photo wait for the footage of its moment. Both recorders put it into the page |
| `mac` | The Swift programs that photograph, record and look at videos on a Mac. Not shipped as source |
| `kits` | What an agent can draw with, each with a guide: classic paintings, the globe, 3D cut-aways, product scenes. Also the sound effects |

Sources and licences are in the `SOURCES.md` of a kit and in [THIRD_PARTY.md](../THIRD_PARTY.md).

## Building the 3D kits

`globe/globe.js` and `cutaway/cutaway.js` are built from the `source` folder next to them. In that folder:

```bash
bun install --frozen-lockfile
bun build index.ts --minify --format=iife --outfile ../globe.js   # or ../cutaway.js
```

`globe/source/countries.json` is the 1:10m border data of Natural Earth, made smaller: small islands left out (except Hoàng Sa and Trường Sa, counted as Vietnam), points closer than about 0.07 degrees joined, and coordinates in hundredths of a degree.

## Names in videos

These are the names of files in the folder of a video. Before December 2026 they had others; `takeworks-pipeline/src/new_names.rs` renames them once, when the app starts, and is the only place that knows the old ones. Old names of sounds and paintings are in each `catalogue.json` and still work, because pages of older videos say them.

| Name in a video | What it is |
|---|---|
| `kit/` | fonts, scripts and kits the page uses |
| `kit/globe.js`, `kit/satellite.js` | the globe and its satellite pictures |
| `kit/cutaway.js`, `cutaway.md` | the cutaway kit and its guide |
| `kit/paintings/`, `paintings.md` | the paintings and their guide |
| `frames/` | frames of a source video, one picture each |
| `effects.md`, `effects.json` | the list of sound effects, and those a video uses |
| `shots/`, `check.json` | photos of every scene, and what the page check found |
| `before.html` | the page before the last change |
| `see-old-*`, `see-document-*` | old videos and documents the agent may look at |
| `plan.json` | the plan of a video cut from footage |

A page that was drawn with the kits of an older version keeps them: their functions had other names. `is_older` in `takeworks-sources` tells the two apart.
