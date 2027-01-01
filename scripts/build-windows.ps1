# Builds WinApril with MSVC and assembles dist\WinApril. Run from a
# "x64 Native Tools Command Prompt for VS 2022" PowerShell. See BUILD.md.
param(
    [Parameter(Mandatory = $true)][string]$QtDir,     # e.g. C:\Qt\6.8.3\msvc2022_64
    [Parameter(Mandatory = $true)][string]$LibMpvDll  # pinned libmpv-2.dll, see BUILD.md
)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$build = Join-Path $root "build"
$dist = Join-Path $root "dist\WinApril"
$triple = "x86_64-pc-windows-msvc"

function Run([string]$exe, [string[]]$argv) {
    & $exe @argv
    if ($LASTEXITCODE -ne 0) { throw "$exe failed with exit code $LASTEXITCODE" }
}

$mpvSha = "cf0c240d16cb0c0761c700e9f1ba0a93f0722b77e2241b6521c1cd625665d069"
if ((Get-FileHash $LibMpvDll -Algorithm SHA256).Hash.ToLower() -ne $mpvSha) { throw "libmpv-2.dll SHA-256 mismatch" }

# Each workspace is built from its own folder so that its .cargo\config.toml applies.
foreach ($p in @(
        @{ dir = "winrust"; args = @("-p", "topbar", "-p", "rust-explorer") },
        @{ dir = "engine"; args = @("-p", "frame-tools") },
        @{ dir = "host"; args = @() })) {
    Push-Location (Join-Path $root $p.dir)
    try { Run "cargo" (@("build", "--release", "--locked", "--target", $triple, "--target-dir", (Join-Path $build $p.dir)) + $p.args) }
    finally { Pop-Location }
}

$env:GIT_HASH = "26f9fc30"
$fs = Join-Path $build "flameshot"
Run "cmake" @("-S", (Join-Path $root "flameshot"), "-B", $fs, "-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release",
    "-DCMAKE_PREFIX_PATH=$QtDir", "-DWINAPRIL_MANAGED=ON")
Run "cmake" @("--build", $fs)

if (Test-Path $dist) { Remove-Item -Recurse -Force $dist }
foreach ($d in "shell", "engine", "capture\translations", "licenses") {
    New-Item -ItemType Directory -Force -Path (Join-Path $dist $d) | Out-Null
}
Copy-Item "$build\host\$triple\release\WinApril.exe" $dist
Copy-Item "$build\host\$triple\release\WinAprilNative.exe" $dist
Copy-Item "$root\browser\DEPENDENCIES.txt" "$dist\licenses\WinApril-dependencies.txt"
Copy-Item "$root\browser\extension", "$root\browser\native.json", "$root\browser\ODM-LICENSE.txt" $dist -Recurse -Force
Copy-Item "$build\winrust\$triple\release\topbar.exe", "$build\winrust\$triple\release\rust-explorer.exe" "$dist\shell"
Copy-Item "$build\engine\$triple\release\frame-tools.exe" "$dist\engine"
Copy-Item $LibMpvDll "$dist\engine\libmpv-2.dll"

$exe = Get-ChildItem $fs -Recurse -Filter flameshot.exe | Select-Object -First 1
if (-not $exe) { throw "flameshot.exe was not produced" }
Copy-Item $exe.FullName "$dist\capture"
Run "$QtDir\bin\windeployqt.exe" @("--release", "--no-translations", "--compiler-runtime", "--no-system-d3d-compiler",
    "$dist\capture\flameshot.exe")
# The toolbar icons are SVG files; windeployqt can miss the module when nothing imports it directly.
Copy-Item "$QtDir\bin\Qt6Svg.dll" "$dist\capture" -Force
foreach ($plugin in "iconengines\qsvgicon.dll", "imageformats\qsvg.dll") {
    New-Item -ItemType Directory -Force -Path (Split-Path "$dist\capture\$plugin") | Out-Null
    Copy-Item "$QtDir\plugins\$plugin" "$dist\capture\$plugin" -Force
}
foreach ($lang in "vi", "en") {
    $qm = Get-ChildItem $fs -Recurse -Filter "Internationalization_$lang.qm" | Select-Object -First 1
    if (-not $qm) { throw "missing translation: $lang" }
    Copy-Item $qm.FullName "$dist\capture\translations"
}

Copy-Item "$root\LICENSE", "$root\NOTICE.md" $dist
Copy-Item "$root\rid\LICENSE" "$dist\licenses\RID-MIT.txt"
Copy-Item "$root\host\assets\tools\LICENSE.txt" "$dist\licenses\Fluent-System-Icons-MIT.txt"
Copy-Item "$root\winrust\LICENSE-MIT" "$dist\licenses\WinRust-MIT.txt"
Copy-Item "$root\winrust\LICENSE-APACHE" "$dist\licenses\WinRust-Apache-2.0.txt"
Copy-Item "$root\engine\THIRD_PARTY_NOTICES.txt" "$dist\licenses\frame-rust-THIRD_PARTY_NOTICES.txt"
Copy-Item "$fs\_deps\kdsingleapplication-src\LICENSE.txt" "$dist\licenses\KDSingleApplication.txt"
Copy-Item "$fs\_deps\qtcolorwidgets-src\COPYING" "$dist\licenses\QtColorWidgets-COPYING.txt"
Write-Host "Assembled: $dist"
