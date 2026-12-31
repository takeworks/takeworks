# Packaging the macOS app

`scripts/release.sh` builds everything and leaves a disk image, an update file and `latest.json` in `$CARGO_TARGET_DIR/release-files/<version>`.

## What the app carries

`TakeWorks.app/Contents/Resources/app` holds the interface, what videos are made with, the built-in skills and the tools. `apps/desktop/src/folders.rs` looks there first and falls back to the source tree, so `cargo run` needs no packaging. Run `cargo build --workspace` once before it: `takeworks-helper`, which agents start, and `takeworks-voice`, which reads with the free voices, have to lie next to the app.

| Tool | Where it comes from | Licence |
|---|---|---|
| ffmpeg, ffprobe | built from the official source with x264 | GPL v3 or later |
| whisper-cli | built from whisper.cpp | MIT |
| takeworks-helper, takeworks-voice | `crates`, built by `scripts/stage-app.sh`. The second contains ONNX Runtime (MIT) | same as TakeWorks |
| Swift helpers | `assets/mac` | same as TakeWorks |

`scripts/build-tools.sh` pins every version and stops if a program depends on anything outside macOS.

## What is downloaded later

- yt-dlp, the first time someone uses a video link: the official release file from github.com/yt-dlp/yt-dlp, about 56 MB on a Mac and 24 MB on Windows. Its checksum is verified and it is kept in `programs/yt-dlp` in the data folder. Sites change often, so a shipped copy would soon stop working. The app looks for a newer one, at most once a day, when a link cannot be read.
- The small listening models (76 MB, English and Vietnamese), the large one (1.6 GB, better at English, and other languages) and the free voices (English 348 MB, Vietnamese 550 MB), when the user presses Install. `crates/takeworks-narration/src/packs.json` names every file with its checksum.

## Signing

Without `APPLE_SIGNING_IDENTITY` the app is signed for this machine only, and macOS warns people who download it. For a release, set the certificate and one way to sign in at Apple:

| Variable | What it is |
|---|---|
| `APPLE_SIGNING_IDENTITY` | the certificate in the keychain, `Developer ID Application: Name (TEAM)` |
| `NOTARY_PROFILE` | the name given to `xcrun notarytool store-credentials`, which keeps the password in the keychain |
| `NOTARY_KEY`, `NOTARY_KEY_ID`, `NOTARY_ISSUER` | instead of the profile: the path of an App Store Connect API key, its ID and the issuer ID. GitHub uses this |

`scripts/release.sh` then does this, and stops at the first thing that is wrong:

1. It signs every program in `tools`, then the app, with a time stamp and the hardened runtime. The app and `record-screen` get `apps/desktop/Entitlements.plist`, because without it the hardened runtime keeps the microphone away. Recording the screen needs no entitlement, only the permission macOS asks for. tinyasr is part of the app's own program, so it has no signature of its own.
2. Apple checks the app, and its ticket is stapled to it, so it opens without a connection too.
3. The update file is packed again with the stapled app and signed with the update key.
4. The disk image is signed, checked by Apple and stapled.
5. The app is taken out of the disk image and out of the update file, and judged with `spctl` as macOS would.

Nothing may write inside the app at run time, because that breaks its signature.
