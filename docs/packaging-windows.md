# Packaging the Windows app

`scripts/package.ps1` builds the app and leaves an installer in `$CARGO_TARGET_DIR/release/bundle/nsis`. It installs for the current user and needs no administrator rights. The installer is not signed yet, so Windows warns people who download it.

GitHub can build it too: the `Windows installer` workflow in `.github/workflows/windows-installer.yml` runs the same script and keeps the installer as an artifact.

`scripts/build-tools.ps1` downloads the programs that ship inside, checks them and puts them in `$CARGO_TARGET_DIR/tools`:

| Tool | Where it comes from | Licence |
|---|---|---|
| ffmpeg, ffprobe | 9.0.2 essentials build from github.com/GyanD/codexffmpeg | GPL v3 or later |
| whisper-cli | release build from github.com/ggml-org/whisper.cpp | MIT |

Use the same ffmpeg version as on macOS, and never a nightly build: one of them reported another start time for parts of online videos.
