#!/usr/bin/env bash
# Builds the programs that ship inside the macOS app, so users do not have to install anything:
# ffmpeg and ffprobe (with x264), whisper-cli, and the Swift helpers.
# It needs uv, which brings cmake.
# They depend on nothing outside macOS itself. Results go to $CARGO_TARGET_DIR/tools.
#
#   scripts/build-tools.sh          build what is missing
#
# ffmpeg is built with x264, so it is under the GPL. See docs/packaging.md.
set -euo pipefail

FFMPEG=9.0.2
FFMPEG_SHA=8c3850283eb25fa026482078a04051e0be17347b09ef81a0849bec15a96e002e
X264=b35605ace3ddf7c1a5d67a2eb553f034aef41d55
WHISPER=23ee03506a91ac3d3f0071b40e66a430eebdfa1d
export MACOSX_DEPLOYMENT_TARGET=13.0

cd "$(dirname "$0")/.."
root=$PWD
target=${CARGO_TARGET_DIR:-$PWD/target}
src=$target/tools-src
out=$target/tools
jobs=$(( $(sysctl -n hw.ncpu) / 2 ))
arch=$(uname -m)
flags="-arch $arch -mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET"
mkdir -p "$src" "$out"

at_commit() { # folder, repository, commit
  [ -d "$src/$1/.git" ] || git init -q "$src/$1"
  git -C "$src/$1" cat-file -e "$3^{commit}" 2>/dev/null || git -C "$src/$1" fetch -q --depth 1 "$2" "$3"
  git -C "$src/$1" checkout -q "$3"
}

build_ffmpeg() {
  [ -x "$out/ffmpeg" ] && [ -x "$out/ffprobe" ] && return
  at_commit x264 https://code.videolan.org/videolan/x264.git "$X264"
  (cd "$src/x264" && ./configure --prefix="$src/x264-built" --enable-static --disable-cli --disable-opencl \
    --extra-cflags="$flags" --extra-ldflags="$flags" && make -j"$jobs" && make install)
  local archive=$src/ffmpeg-$FFMPEG.tar.xz
  [ -f "$archive" ] || curl -fsSL -o "$archive" "https://ffmpeg.org/releases/ffmpeg-$FFMPEG.tar.xz"
  echo "$FFMPEG_SHA  $archive" | shasum -a 256 -c -
  tar -xf "$archive" -C "$src"
  # Homebrew libraries on the build machine must not slip in, so everything optional is off unless named here.
  # ffmpeg asks pkg-config about x264 and nothing else, so a tiny stand-in answers and nobody has to install it.
  cat > "$src/pkg-config" <<STUB
#!/bin/sh
case " \$* " in
  *" --version "*) echo 2.0; exit ;;
  *" x264 "*) ;;
  *) exit 1 ;;
esac
case " \$* " in
  *" --cflags "*) echo "-I$src/x264-built/include" ;;
  *" --libs "*) echo "-L$src/x264-built/lib -lx264" ;;
esac
STUB
  chmod +x "$src/pkg-config"
  (cd "$src/ffmpeg-$FFMPEG" && ./configure --arch="$arch" --cc=clang --pkg-config="$src/pkg-config" --disable-autodetect --disable-doc --disable-ffplay \
    --disable-debug --enable-gpl --enable-version3 --enable-videotoolbox --enable-audiotoolbox --enable-zlib --enable-securetransport \
    --extra-cflags="$flags -I$src/x264-built/include" --extra-ldflags="$flags -L$src/x264-built/lib" --enable-libx264 \
    && make -j"$jobs" ffmpeg ffprobe)
  cp "$src/ffmpeg-$FFMPEG/ffmpeg" "$src/ffmpeg-$FFMPEG/ffprobe" "$out/"
  strip -x "$out/ffmpeg" "$out/ffprobe"
}

build_whisper() {
  [ -x "$out/whisper-cli" ] && return
  at_commit whisper https://github.com/ggml-org/whisper.cpp.git "$WHISPER"
  uvx -q cmake -S "$src/whisper" -B "$src/whisper-built" -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF \
    -DGGML_METAL_EMBED_LIBRARY=ON -DGGML_NATIVE=OFF -DWHISPER_BUILD_TESTS=OFF -DCMAKE_OSX_DEPLOYMENT_TARGET="$MACOSX_DEPLOYMENT_TARGET"
  uvx -q cmake --build "$src/whisper-built" --target whisper-cli -j "$jobs"
  cp "$src/whisper-built/bin/whisper-cli" "$out/"
}

build_helpers() {
  mkdir -p "$out/mac"
  local helper
  for helper in "$out"/mac/*; do
    # a build folder of an older version holds helpers that have another name now
    [ -e "$root/assets/mac/$(basename "$helper").swift" ] || rm -f "$helper"
  done
  for helper in "$root"/assets/mac/*.swift; do
    local binary=$out/mac/$(basename "$helper" .swift)
    [ "$binary" -nt "$helper" ] || swiftc -O -swift-version 5 -target "$arch-apple-macos$MACOSX_DEPLOYMENT_TARGET" "$helper" -o "$binary"
  done
}

for job in ${TOOLS:-ffmpeg whisper helpers}; do
  case $job in
    ffmpeg | whisper | helpers) "build_$job" ;;
  esac
done

# Anything outside macOS would be missing on another Mac.
for binary in "$out"/ffmpeg "$out"/ffprobe "$out"/whisper-cli "$out"/mac/*; do
  [ -x "$binary" ] || continue
  if otool -L "$binary" | tail -n +2 | grep -vE '^[[:space:]]+(/usr/lib/|/System/)'; then
    echo "$binary depends on something outside macOS" >&2
    exit 1
  fi
done
echo "Tools are in $out"
