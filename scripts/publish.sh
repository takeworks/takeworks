#!/usr/bin/env bash
# Publishes a built version: the installers on takeworks/takeworks-release, and a post with links on takeworks/takeworks.
#
#   scripts/publish.sh <folder>
#
# The folder holds what release.sh and package.ps1 made: the disk image, the update file, latest.json and the Windows
# installer. The tag v<version> has to be on GitHub already. RELEASE_TOKEN may write to takeworks-release and GH_TOKEN to
# takeworks; without them `gh` uses its own sign-in. Safe to run again after a failure.
set -euo pipefail

folder=$(cd "${1:?"usage: scripts/publish.sh <folder>"}" && pwd)
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
tag=v$version
notes=docs/releases/$version.md
source=takeworks/takeworks
installers=takeworks/takeworks-release
key=${TAKEWORKS_SIGNING_KEY:-$HOME/.tauri/takeworks.key}
mac=TakeWorks_${version}_aarch64.dmg
update=TakeWorks_${version}_aarch64.app.tar.gz
windows=TakeWorks_${version}_x64-setup.exe

for file in "$notes" "$key" "$folder/$mac" "$folder/$update" "$folder/$windows" "$folder/latest.json"; do
  [ -s "$file" ] || { echo "Missing or empty: $file" >&2; exit 1; }
done

there() { GH_TOKEN=${RELEASE_TOKEN:-${GH_TOKEN:-}} gh "$@" --repo "$installers"; }
here() { gh "$@" --repo "$source"; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

downloads=https://github.com/$installers/releases/download/$tag
install_notes() { # link to the Mac file, link to the Windows file
  cat <<TEXT

### Download

- **Mac** (Apple chip, macOS 13.4 or later): $1. Open it and drag TakeWorks to Applications. It is signed and checked by Apple.
- **Windows** (64-bit, Windows 10 or 11): $2. It is not signed yet, so Windows shows a warning: choose More info, then Run anyway.

Already using TakeWorks? The app tells you when the update is ready.
TEXT
}
{ cat "$notes"; install_notes "[$mac]($downloads/$mac)" "[$windows]($downloads/$windows)"; } > "$work/installers.md"
{ cat "$work/installers.md"; printf '\nThe installers are kept in [takeworks-release](https://github.com/%s/releases/tag/%s). The files below are the source code.\n' "$installers" "$tag"; } > "$work/source.md"

state=$(there release view "$tag" --json isDraft --jq .isDraft 2> /dev/null || echo none)
if [ "$state" != false ]; then
  (cd apps/desktop && bunx @tauri-apps/cli@2.13.1 signer sign --private-key-path "$key" --password "${TAKEWORKS_SIGNING_PASSWORD:-}" "$folder/$windows" > /dev/null)
  # adds Windows to the update list, and stops when a signature was made with a key the app does not know
  python3 - "$folder" "$windows" "$downloads/$windows" "$version" <<'PY'
import base64, json, pathlib, sys

folder, windows, url, version = pathlib.Path(sys.argv[1]), *sys.argv[2:]
file = folder / "latest.json"
latest = json.loads(file.read_text())
latest["platforms"]["windows-x86_64"] = {"signature": (folder / f"{windows}.sig").read_text().strip(), "url": url}


def key_of(text):
    return base64.b64decode(base64.b64decode(text).decode().splitlines()[1])[2:10]


known = key_of(json.loads(pathlib.Path("apps/desktop/tauri.conf.json").read_text())["plugins"]["updater"]["pubkey"])
wrong = [name for name, platform in latest["platforms"].items() if key_of(platform["signature"]) != known]
if wrong or latest["version"] != version or set(latest["platforms"]) != {"darwin-aarch64", "windows-x86_64"}:
    sys.exit(f"latest.json is not right: version {latest['version']}, another key for {wrong}, platforms {list(latest['platforms'])}")
file.write_text(json.dumps(latest, indent=2) + "\n")
PY

  [ "$state" = true ] || there release create "$tag" --draft --title "TakeWorks $version" --notes-file "$work/installers.md"
  # a draft reaches nobody, so the files are compared before it is published
  for file in "$mac" "$update" "$windows" latest.json; do
    there release upload "$tag" "$folder/$file" --clobber
    sent=$(there release view "$tag" --json assets --jq ".assets[] | select(.name == \"$file\") | .digest")
    [ "$sent" = "sha256:$(shasum -a 256 "$folder/$file" | cut -d ' ' -f 1)" ] || { echo "GitHub holds another $file" >&2; exit 1; }
  done
  there release edit "$tag" --draft=false --latest
fi

here release view "$tag" > /dev/null 2>&1 || here release create "$tag" --verify-tag --latest --title "TakeWorks $version" --notes-file "$work/source.md"
echo "TakeWorks $version is out: https://github.com/$installers/releases/tag/$tag"
