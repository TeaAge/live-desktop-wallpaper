# Builds the Windows wallpaper (windmill-wallpaper.exe) into dist\.
#
#   powershell -ExecutionPolicy Bypass -File build_wallpaper.ps1          # build only
#   powershell -ExecutionPolicy Bypass -File build_wallpaper.ps1 -Start   # build and start the wallpaper
#
# Without arguments the exe opens its settings window (the launcher); with --hintergrund it
# runs as the wallpaper.
#
# Uses the MSVC toolchain when the Visual C++ build tools are installed. Otherwise it uses the
# GNU toolchain, which brings its own linker (installed on first use, no admin rights needed).
# A running wallpaper is stopped first, because Windows locks the running exe.

param([switch]$Start)

$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot

$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }
$rustup = Join-Path $env:USERPROFILE '.cargo\bin\rustup.exe'
if (-not (Test-Path $rustup)) { $rustup = 'rustup' }

if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'wm-target' }

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$msvc = $false
if (Test-Path $vswhere) {
    $msvc = [bool](& $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
}

$cargoArgs = @()
if (-not $msvc) {
    $gnu = 'stable-x86_64-pc-windows-gnu'
    if (-not (& $rustup toolchain list | Select-String -SimpleMatch $gnu)) {
        Write-Host "Installing the Rust GNU toolchain (brings its own linker)..."
        & $rustup toolchain install $gnu --profile minimal
        if ($LASTEXITCODE -ne 0) { throw 'rustup toolchain install failed' }
    }
    $cargoArgs += "+$gnu"
    # Keep GNU and MSVC build output apart.
    $env:CARGO_TARGET_DIR = "$($env:CARGO_TARGET_DIR)-gnu"
}
$built = Join-Path $env:CARGO_TARGET_DIR 'release\windmill-wallpaper.exe'
$dist = Join-Path $root 'dist'
$target = Join-Path $dist 'windmill-wallpaper.exe'
$targetRelease = Join-Path $dist 'Windmuehle.exe'

# Windows locks a running exe: stop wallpapers started from the build output or from either
# copy in dist (the copy named like the release download has another process name).
function Stop-Wallpaper {
    $paths = @($built, $target, $targetRelease)
    $running = @(Get-Process windmill-wallpaper, Windmuehle -ErrorAction SilentlyContinue |
        Where-Object { $paths -contains $_.Path })
    if ($running) {
        Write-Host "Stopping the running wallpaper..."
        Start-Process $running[0].Path -ArgumentList '--beenden' -Wait
        $running | Wait-Process -Timeout 10 -ErrorAction SilentlyContinue
        $running | Where-Object { -not $_.HasExited } | Stop-Process -Force
    }
}
Stop-Wallpaper

$cargoArgs += 'build', '--manifest-path', (Join-Path $root 'Cargo.toml'), '-p', 'windmill-wallpaper', '--release'
& $cargo @cargoArgs
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }

New-Item -ItemType Directory -Force $dist | Out-Null
Stop-Wallpaper
Copy-Item $built $target -Force
# The same exe under the name users download from the release page.
Copy-Item $built $targetRelease -Force
Write-Host "Built: $target ($([math]::Round((Get-Item $target).Length / 1KB)) KB) and dist\Windmuehle.exe"

if ($Start) {
    Start-Process $target -ArgumentList '--hintergrund'
    Write-Host "Started. The menu is in the tray icon at the bottom right of the taskbar."
}
