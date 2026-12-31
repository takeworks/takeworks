#!/usr/bin/env bash
# Builds a signed macOS release and puts it on takeworks/takeworks-release as a draft.
#
#   scripts/release.sh notes.md             build, then create a draft release
#   scripts/release.sh notes.md --no-upload build only
#
# With APPLE_SIGNING_IDENTITY (a "Developer ID Application" certificate) everything is signed with it, and with
# NOTARY_PROFILE (made by `xcrun notarytool store-credentials`) Apple checks the app and the disk image. See docs/packaging.md.
#
# Users get the update only after the draft is published by hand on GitHub.
# The version comes from `version` in the root Cargo.toml.
set -euo pipefail

cd "$(dirname "$0")/.."
notes=${1:?"usage: scripts/release.sh notes.md [--no-upload]"}
upload=${2:-}
repo=takeworks/takeworks-release
key=${TAKEWORKS_SIGNING_KEY:-$HOME/.tauri/takeworks.key}

[ -s "$notes" ] || { echo "The notes file is missing or empty: $notes" >&2; exit 1; }
[ -s "$key" ] || { echo "The signing key is missing: $key" >&2; exit 1; }

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
target=${CARGO_TARGET_DIR:-$PWD/target}
arch=$(uname -m | sed 's/arm64/aarch64/')
out=$target/release-files/$version
file=TakeWorks_${version}_$arch.app.tar.gz

identity=${APPLE_SIGNING_IDENTITY:--}
profile=${NOTARY_PROFILE:-}
app=$target/release/bundle/macos/TakeWorks.app

if [ "$upload" != --no-upload ] && { [ "$identity" = - ] || [ -z "$profile" ]; }; then
  echo "A release has to be signed and notarized: set APPLE_SIGNING_IDENTITY and NOTARY_PROFILE" >&2
  exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Sends a zip or a disk image to Apple and waits. When Apple says no, its reasons are printed.
notarize() {
  xcrun notarytool submit "$1" --keychain-profile "$profile" --wait --timeout 30m --output-format json > "$work/answer.json" || true
  local id status
  id=$(plutil -extract id raw -o - "$work/answer.json" 2>/dev/null || true)
  status=$(plutil -extract status raw -o - "$work/answer.json" 2>/dev/null || true)
  echo "Notarization of $(basename "$1"): ${status:-no answer}"
  [ "$status" = Accepted ] && return
  [ -z "$id" ] || xcrun notarytool log "$id" --keychain-profile "$profile" >&2
  return 1
}

# Every program inside has to be signed by the same team, with a time stamp and the hardened runtime.
check_signatures() {
  local program about
  codesign --verify --deep --strict "$1"
  [ "$identity" != - ] || return 0
  while IFS= read -r -d '' program; do
    file -b "$program" | grep -q Mach-O || continue
    about=$(codesign -dvv "$program" 2>&1)
    if ! grep -q 'flags=.*runtime' <<< "$about" || ! grep -q '^Timestamp=' <<< "$about" || ! grep -qF "Authority=$identity" <<< "$about"; then
      echo "Not signed for release: $program" >&2
      return 1
    fi
  done < <(find "$1" -type f -print0)
}

(cd apps/ui && bun install --frozen-lockfile && bun run build)
scripts/build-tools.sh
stage=$(scripts/stage-app.sh | tail -1)

# Apple only accepts an app whose inner programs are signed the same way as the app itself.
if [ "$identity" != - ]; then
  find "$stage/tools" -type f -print0 | while IFS= read -r -d '' tool; do
    file -b "$tool" | grep -q Mach-O || continue
    # the hardened runtime keeps the microphone away from a program that does not ask for it here
    case $(basename "$tool") in
      record-screen) entitlements=(--entitlements apps/desktop/Entitlements.plist) ;;
      *) entitlements=() ;;
    esac
    codesign --force --options runtime --timestamp ${entitlements[@]+"${entitlements[@]}"} --sign "$identity" "$tool"
  done
fi

(
  cd apps/desktop
  export TAURI_SIGNING_PRIVATE_KEY=$key TAURI_SIGNING_PRIVATE_KEY_PASSWORD=${TAKEWORKS_SIGNING_PASSWORD:-}
  bunx @tauri-apps/cli@2 build --config "{\"bundle\":{\"resources\":{\"$stage/\":\"app/\"},\"macOS\":{\"signingIdentity\":\"$identity\"}}}"
)

check_signatures "$app"

if [ "$identity" != - ] && [ -n "$profile" ]; then
  ditto -c -k --keepParent "$app" "$work/TakeWorks.zip"
  notarize "$work/TakeWorks.zip"
  xcrun stapler staple -q "$app"
  # the update was packed before Apple's ticket was in the app
  COPYFILE_DISABLE=1 tar -czf "$app.tar.gz" -C "$(dirname "$app")" TakeWorks.app
  (cd apps/desktop && bunx @tauri-apps/cli@2 signer sign --private-key-path "$key" --password "${TAKEWORKS_SIGNING_PASSWORD:-}" "$app.tar.gz" > /dev/null)
elif [ "$identity" != - ]; then
  echo "Signed but not notarized, because NOTARY_PROFILE is not set" >&2
fi

mkdir -p "$out"

# First install: a disk image whose window shows where to drag the app. dmgbuild writes the layout itself, so no Finder window opens.
dmg=TakeWorks_${version}_$arch.dmg
installer=apps/desktop/installer
rm -f "$out/$dmg"
uvx -q dmgbuild@1.6.5 -s "$installer/settings.py" -D "app=$app" \
  -D "icon=apps/desktop/icons/icon.icns" -D "background=$installer/background.png" TakeWorks "$out/$dmg"
if [ "$identity" != - ]; then
  codesign --force --timestamp --sign "$identity" "$out/$dmg"
  if [ -n "$profile" ]; then
    notarize "$out/$dmg"
    xcrun stapler staple -q "$out/$dmg"
  fi
fi

# What people get: the app out of the disk image and out of the update, as macOS will judge it.
mkdir "$work/image" "$work/update"
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$work/image" "$out/$dmg"
tar -xzf "$app.tar.gz" -C "$work/update"
# The words count, not the exit code: with Gatekeeper turned off on this Mac, spctl accepts everything.
notarized() { spctl --assess -vv "$@" 2>&1 | grep -qx 'source=Notarized Developer ID'; }
judge() {
  check_signatures "$1" || return 1
  [ "$identity" != - ] && [ -n "$profile" ] || return 0
  xcrun stapler validate -q "$1" && notarized --type execute "$1"
}
good=yes
judge "$work/image/TakeWorks.app" || good=no
judge "$work/update/TakeWorks.app" || good=no
if [ "$identity" != - ] && [ -n "$profile" ]; then
  notarized --type open --context context:primary-signature "$out/$dmg" || good=no
fi
hdiutil detach -quiet "$work/image"
[ $good = yes ] || { echo "macOS would not accept the app as it was packed" >&2; exit 1; }
cp "$app.tar.gz" "$out/$file"
python3 - "$version" "$notes" "$app.tar.gz.sig" \
  "https://github.com/$repo/releases/download/v$version/$file" "darwin-$arch" > "$out/latest.json" <<'PY'
import datetime, json, pathlib, sys

version, notes, signature, url, platform = sys.argv[1:]
print(json.dumps({
    "version": version,
    "notes": pathlib.Path(notes).read_text().strip(),
    "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "platforms": {platform: {"signature": pathlib.Path(signature).read_text().strip(), "url": url}},
}, indent=2))
PY

echo "Built $version in $out"
[ "$upload" = --no-upload ] && exit
gh release create "v$version" --repo "$repo" --draft --title "TakeWorks $version" --notes-file "$notes" "$out/$dmg" "$out/$file" "$out/latest.json"
