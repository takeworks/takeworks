# Updates and releases

Source code lives in `takeworks/takeworks`. Downloads live in `takeworks/takeworks-release`, which holds no source code.

## How the app updates

1. Twenty seconds after opening, and then every six hours, the app reads `latest.json` from the newest release. Users can turn this off in Settings.
2. A newer version is downloaded in the background and checked against the public key in `apps/desktop/tauri.conf.json`. A file that does not match is thrown away.
3. The sidebar shows "Restart to update". Nothing is installed until the user presses it, and it is refused while a video is being made.
4. The app replaces itself and starts again. Videos, projects and settings live outside the app and are not touched.

The code is in `apps/desktop/src/updates.rs`. The interface reads `GET /api/update` and sends `check` or `install` to `POST /api/update`.

## Making a release

1. Raise `version` in the root `Cargo.toml`, and run `cargo check` so `Cargo.lock` follows.
2. Write what changed, in plain words, in `docs/releases/<version>.md`. People read it in the app, on both GitHub pages and on takeworks.app/changelog.
3. Get both on `main`, then push the tag:

   ```sh
   git tag v0.1.2 && git push origin v0.1.2
   ```

`.github/workflows/release.yml` does the rest: it runs the tests, builds the Mac app and has Apple check it, builds the Windows installer and tries it, signs the updates, and publishes. The installers go to `takeworks-release`, and `takeworks` gets a post that links to them. If any step fails, nothing is published. The download page of takeworks.app reads the newest version by itself.

A tag such as `v0.1.2-try1` does everything except publishing. "Run workflow" on GitHub builds without any key.

### The keys

They are in the `release` environment of the repository, which only opens for tags that start with `v`:

| Secret | What it is |
|---|---|
| `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD` | the Developer ID Application certificate with its key, as base64 of a `.p12` file, and the password of that file |
| `NOTARY_KEY`, `NOTARY_KEY_ID`, `NOTARY_ISSUER` | an App Store Connect API key with the Developer role: the text of the `.p8` file, its ID and the issuer ID |
| `UPDATE_KEY` | the private update key, see below |
| `RELEASE_TOKEN` | a fine-grained token that may write the contents of `takeworks-release` and nothing else. It expires, so note the date |

### By hand

`scripts/release.sh` builds the Mac files, `scripts/package.ps1` the Windows installer, and `scripts/publish.sh <folder>` publishes them once the tag is on GitHub.

## The signing key

The private key is at `~/.tauri/takeworks.key` on the release machine and in the `release` environment. It is never committed. Keep a backup somewhere safe: without it, installed copies can no longer be updated.

## Menu bar and notifications

`apps/desktop/src/menu_bar.rs` shows what is being made and lists recent videos. `notifications.rs` tells the user when a video is ready, waits for them or got stuck, but only while they are not looking at the window. macOS asks for permission the first time a video starts. It refuses apps that run from a temporary folder, so test from `~/Applications`.
