# Third-party material

TakeWorks is AGPL-3.0. What is listed here belongs to others and keeps its own license.

## Code

| What | License |
|---|---|
| Knowns UI, free components (`apps/ui/src/components/ui/knowns`, `apps/ui/src/lib/knowns`) | MIT |
| Emoji data, from emojibase-data | MIT |
| React, clsx, tailwind-merge | MIT |
| class-variance-authority | Apache-2.0 |
| three.js, inside `assets/kits/globe/globe.js` and `assets/kits/cutaway/cutaway.js` | MIT, see `LICENSE-three.txt` beside each |
| YuNet, the model that finds faces (`crates/takeworks-faces/model`), by Shiqi Yu | MIT |
| MediaPipe Selfie Segmentation, the fallback model that separates a person from the background (`crates/takeworks-cutout/model`), by Google (ONNX export by onnx-community) | Apache-2.0 |
| sea-g2p (`vendor/sea-g2p`), by Phạm Nguyễn Ngọc Bảo, with one small change | Apache-2.0 |
| tinyasr, which hears speech, at the commit named in `Cargo.toml` (the release on crates.io is GPL-3.0-or-later) | Apache-2.0 |
| Product explainer & motion B-roll skills (`skills/product-journey`, `skills/hype-launch`, `skills/product-demo`, `skills/motion-broll`), adapted from `Barty-Bart/motion-graphics` by Bart | MIT |
| Rust packages in `Cargo.lock` | mostly MIT or Apache-2.0. cssparser, dtoa-short, option-ext and selectors: MPL-2.0. webpki-root-certs: CDLA-Permissive-2.0. kamadak-exif: BSD-2-Clause |

## Programs shipped inside the app

| What | License |
|---|---|
| ffmpeg and ffprobe, built with x264 | GPL-3.0-or-later. `scripts/build-tools.sh` names the exact source and how it is built |
| whisper.cpp | MIT |
| ONNX Runtime, inside `takeworks-voice` | MIT |

yt-dlp, the voices and the listening models are downloaded later from their makers, not shipped. With the voices come the dictionaries of misaki and g2p_en (Apache-2.0) and the tagger of spaCy (MIT). Kokoro, VieNeu and the MOSS audio decoder are Apache-2.0. So are the small listening models of tinyasr, which were trained mostly on YODAS (CC BY 3.0, ESPnet); Silero VAD, which comes with them, and the large Whisper model are MIT.

## Fonts

All under the SIL Open Font License 1.1: Anton, Be Vietnam Pro, Fraunces, JetBrains Mono, Patrick Hand, Phudu, Playfair Display, Space Grotesk.

## Pictures

- **People in the demo pictures** of `skills`: invented, generated with Gemini through Antigravity. None is a real person.
- **Paintings** in `assets/kits/paintings`: public domain. Each one's source page is in `SOURCES.md` there.
- **Photos in the demo pictures** of `skills/rewind`: Alexander Shustov, André Spieker, Margaret Barley and Anders Jildén, from Unsplash, under the Unsplash License.
- **Satellite pictures** in `assets/kits/globe`: EOxCloudless 2016 by EOX IT Services GmbH, contains modified Copernicus Sentinel data 2016, CC BY 4.0. Videos that show them carry this credit on screen.
- **Earth texture**: NASA Blue Marble, public domain.
- **Borders**: Natural Earth, public domain.
- **Place search**: OpenStreetMap contributors, through Nominatim. Credited on screen when used.

## Sounds

Everything in `assets/kits/sounds` is CC0 1.0: made for TakeWorks, from OpenGameArt packs by rubberduck and laleksic, or from CC0 1.0 UI/motion packs by Kenney (`kenney.nl`) and Freesound contributors curated via `Barty-Bart/motion-graphics`. The source of each file is in `SOURCES.md` there. The music is composed by the app itself.

## Names and logos

The logos of agents, models and services in `apps/ui/src/lib/knowns/icons` belong to their owners and only say which product is meant. See `LICENSES.md` there.
