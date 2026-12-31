# Downloads the programs that ship inside the Windows app, checks them, and puts them in $env:CARGO_TARGET_DIR\tools.
# The Mac counterpart is build-tools.sh. ffmpeg is built with x264, so it is under the GPL. See docs/packaging.md.
$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PSScriptRoot '..\target' }
$src = Join-Path $target 'tools-src'; $out = Join-Path $target 'tools'
New-Item -ItemType Directory -Force $src, $out | Out-Null

# the same version as on the Mac, never a nightly build: see docs/packaging-windows.md
$ffmpeg = 'ffmpeg-9.0.2-essentials_build'
$downloads = @(
  @{ name = "$ffmpeg.zip"; url = "https://github.com/GyanD/codexffmpeg/releases/download/9.0.2/$ffmpeg.zip"; sha = '60f467265b1e312373dbcd92200c2618a74850f98d3d078e94296bb3fa2047ba' },
  @{ name = 'whisper.zip'; url = 'https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip'; sha = 'ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b' }
)
foreach ($d in $downloads) {
  $file = Join-Path $src $d.name
  if (-not (Test-Path $file)) { curl.exe -fsSL --retry 3 -o "$file.part" $d.url; if ($LASTEXITCODE) { throw "could not download $($d.url)" }; Move-Item "$file.part" $file }
  if ((Get-FileHash $file -Algorithm SHA256).Hash -ne $d.sha) { throw "$($d.name) is not the file that was expected" }
  $folder = Join-Path $src ($d.name -replace '\.zip$', '')
  New-Item -ItemType Directory -Force $folder | Out-Null
  tar.exe -xf $file -C $folder
}
Copy-Item "$src\$ffmpeg\$ffmpeg\bin\ffmpeg.exe", "$src\$ffmpeg\$ffmpeg\bin\ffprobe.exe" $out -Force
$whisper = Get-ChildItem "$src\whisper" -Recurse -Filter whisper-cli.exe | Select-Object -First 1
Copy-Item $whisper.FullName $out -Force
Get-ChildItem $whisper.DirectoryName -Filter *.dll | Copy-Item -Destination $out -Force
Write-Output "Tools are in $out"
