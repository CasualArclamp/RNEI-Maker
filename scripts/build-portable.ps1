# made by CasualArclamp
# Builds rnei-maker.exe for 64-bit Windows 10/11 that needs nothing installed: the
# C runtime is linked statically (no Visual C++ redistributable). The result goes to
# exe\ (git-ignored). Put it beside dechamdrm-gui.exe, and the Carousel kind of
# DecHAMDRM opens it with "Change in RNEI maker". (From DecDSSS.)
#
#   powershell -ExecutionPolicy Bypass -File scripts\build-portable.ps1
#
# Builds in target\portable, so the usual target directory and its cache stay as
# they are.
param(
    [string]$Root = (Split-Path -Parent $PSScriptRoot),
    [string]$Out = ""
)

$ErrorActionPreference = "Stop"
$triple = "x86_64-pc-windows-msvc"
if ($Out -eq "") { $Out = Join-Path $Root "exe" }

# With an explicit --target the flags reach only the executable (and the C code that
# cc builds for it: libwebp), not build scripts and proc macros.
$env:RUSTFLAGS = "-C target-feature=+crt-static"
$env:CARGO_TARGET_DIR = Join-Path $Root "target\portable"

Push-Location $Root
try {
    cargo build --release --target $triple
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
    New-Item -ItemType Directory -Force $Out | Out-Null
    $built = Join-Path $env:CARGO_TARGET_DIR "$triple\release\rnei-maker.exe"
    if (Select-String -Path $built -Pattern "vcruntime140", "api-ms-win-crt" -SimpleMatch -Quiet) {
        throw "rnei-maker.exe imports a C runtime DLL: not a static build"
    }
    Copy-Item $built (Join-Path $Out "rnei-maker.exe") -Force
    $item = Get-Item (Join-Path $Out "rnei-maker.exe")
    "{0}  {1:N1} MB  {2}" -f $item.FullName, ($item.Length / 1MB), (Get-FileHash $item.FullName -Algorithm SHA256).Hash
} finally {
    Pop-Location
}
