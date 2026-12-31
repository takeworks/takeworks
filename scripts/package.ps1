# Builds the Windows installer. The Mac counterpart is release.sh. The result is not signed yet, so Windows warns about it.
#   powershell -ExecutionPolicy Bypass -File scripts\package.ps1
# Needs Rust with the MSVC build tools, and Bun. The interface has to be built already (apps\ui\dist).
$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'
Set-Location (Join-Path $PSScriptRoot '..')
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = Join-Path $PWD 'target' }
$target = $env:CARGO_TARGET_DIR; $stage = Join-Path $target 'stage'
if (-not (Test-Path 'apps\ui\dist\app.js')) { throw 'Build the interface first: cd apps\ui; bun run build' }

& "$PSScriptRoot\build-tools.ps1"
cmd /c "cargo build --release -p takeworks-frames -p takeworks-helper -p takeworks-voice 2>&1"; if ($LASTEXITCODE) { throw 'the recorder, the helper or the voices did not build' }

# exit codes below 8 are successes
function Mirror($from, $to, $more) { robocopy $from $to /MIR /NFL /NDL /NJH /NJS /NP @more | Out-Null; if ($LASTEXITCODE -ge 8) { throw "could not copy $from" } }
# the sources of the drawing kits and of the Mac helpers stay out
Mirror 'assets' "$stage\assets" @('/XD', "$PWD\assets\mac", 'source', '/XF', '.*')
# a build folder of an older version still holds this one
Remove-Item "$stage\legacy" -Recurse -Force -ErrorAction SilentlyContinue
Mirror 'skills' "$stage\skills" @('/XF', '.*')
Mirror 'apps\ui\dist' "$stage\apps\ui\dist" @('/XF', '.*')
Mirror "$target\tools" "$stage\tools" @('/XF', 'uv.exe')
Copy-Item "$target\release\takeworks-frames.exe", "$target\release\takeworks-helper.exe", "$target\release\takeworks-voice.exe" "$stage\tools" -Force

$settings = Join-Path $target 'windows.json'
$resources = @{ ($stage.Replace('\', '/') + '/') = 'app/' }
$json = @{ bundle = @{ targets = @('nsis'); createUpdaterArtifacts = $false; resources = $resources; windows = @{ webviewInstallMode = @{ type = 'downloadBootstrapper' }; nsis = @{ installMode = 'currentUser'; installerIcon = 'icons/icon.ico'; installerHooks = 'installer/windows.nsh' } } } } | ConvertTo-Json -Depth 8
[IO.File]::WriteAllText($settings, $json)
Push-Location apps\desktop
cmd /c "bunx @tauri-apps/cli@2.13.1 build --config $settings 2>&1"; $code = $LASTEXITCODE
Pop-Location
if ($code) { throw 'the installer did not build' }
Get-ChildItem "$target\release\bundle\nsis\*.exe" | ForEach-Object { "{0} {1:N0} MB" -f $_.FullName, ($_.Length / 1MB) }
