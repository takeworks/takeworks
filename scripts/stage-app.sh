#!/usr/bin/env bash
# Collects everything the packaged app carries into one folder: the interface, what videos are made with, the skills
# and the tools. Prints the folder. Needs scripts/build-tools.sh to have run.
set -euo pipefail

cd "$(dirname "$0")/.."
target=${CARGO_TARGET_DIR:-$PWD/target}
stage=$target/stage
[ -x "$target/tools/ffmpeg" ] && [ -x "$target/tools/whisper-cli" ] || { echo "Run scripts/build-tools.sh first" >&2; exit 1; }
[ -f apps/ui/dist/app.js ] || { echo "Build the interface first: cd apps/ui && bun run build" >&2; exit 1; }

mkdir -p "$stage/apps/ui"
# the sources of the drawing kits and of the helpers stay out; the built helpers are in tools/mac
rsync -a --delete --delete-excluded --exclude '.*' --exclude /mac --exclude source assets/ "$stage/assets/"
# a build folder of an older version still holds these
rm -rf "$stage/legacy" "$stage/templates"
rsync -a --delete --exclude '.*' skills/ "$stage/skills/"
rsync -a --delete --exclude '.*' apps/ui/dist/ "$stage/apps/ui/dist/"
# a build folder of an older version still holds uv
rsync -a --delete --delete-excluded --exclude uv "$target/tools/" "$stage/tools/"
# the program agents start has to be there on its own, because a sandbox starts it; the voices run in one too
cargo build --release --locked -p takeworks-helper -p takeworks-voice
cp "$target/release/takeworks-helper" "$target/release/takeworks-voice" "$stage/tools/"

if grep -rIlE '(^|[^A-Za-z])sk-[A-Za-z0-9_-]{20,}|sk_[a-f0-9]{40,}|/Users/[a-z]+/' "$stage" --include='*.js' --include='*.json' --include='*.md' --include='*.html'; then
  echo "The files above contain a key or a path from this computer" >&2
  exit 1
fi
echo "$stage"
