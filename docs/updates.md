# Updates and releases

Source code lives in `takeworks/takeworks`. Downloads live in `takeworks/takeworks-release`, which holds no source code.

## How the app updates

1. Twenty seconds after opening, and then every six hours, the app reads `latest.json` from the newest release. Users can turn this off in Settings.
2. A newer version is downloaded in the background and checked against the public key in `apps/desktop/tauri.conf.json`. A file that does not match is thrown away.
3. The sidebar shows "Restart to update". Nothing is installed until the user presses it, and it is refused while a video is being made.
4. The app replaces itself and starts again. Videos, projects and settings live outside the app and are not touched.

The code is in `apps/desktop/src/updates.rs`. The interface reads `GET /api/update` and sends `check` or `install` to `POST /api/update`.

## Making a release

1. Raise `version` in the root `Cargo.toml`.
2. Write what changed, in plain words, in a file.
3. Run `scripts/release.sh notes.md` with the certificate and the notary profile set, see [packaging](packaging.md#signing). It builds, signs, has Apple check it, and creates a draft.
4. Read the draft on GitHub, then publish it. Users receive it only from that moment.

## The signing key

The private key is at `~/.tauri/takeworks.key` on the release machine and is never committed. Keep a backup somewhere safe: without it, installed copies can no longer be updated.

## Menu bar and notifications

`apps/desktop/src/menu_bar.rs` shows what is being made and lists recent videos. `notifications.rs` tells the user when a video is ready, waits for them or got stuck, but only while they are not looking at the window. macOS asks for permission the first time a video starts. It refuses apps that run from a temporary folder, so test from `~/Applications`.
