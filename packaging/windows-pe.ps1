# SPDX-License-Identifier: MIT
[CmdletBinding()]
param([Parameter(Mandatory = $true)][string]$OutputDirectory)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$dest = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$target = 'x86_64-pc-windows-msvc'
$oldFlags = $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS
$oldTarget = $env:CARGO_TARGET_DIR
Push-Location -LiteralPath $repo
try {
    # No updater configuration is passed to PE. Build in a separate tree so
    # the ordinary installer cannot accidentally pick up this binary.
    foreach ($var in @('NOTEPADCP_UPDATE_PUBLIC_KEY','NOTEPADCP_UPDATE_FEED_URL','NOTEPADCP_UPDATE_ARTIFACT_ORIGIN','RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS')) {
        if ([Environment]::GetEnvironmentVariable($var, 'Process')) {
            throw "Do not set $var for this isolated portable build."
        }
    }
    $env:CARGO_TARGET_DIR = Join-Path $repo 'target\winpe'
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
    cargo build --locked --release --target $target --features winpe-fonts --bin NotepadCP
    if ($LASTEXITCODE -ne 0) { throw 'WinPE build failed.' }
    $binary = Join-Path $env:CARGO_TARGET_DIR "$target\release\NotepadCP.exe"
    if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) { throw 'Missing WinPE binary.' }
    $vswhere = Join-Path "${env:ProgramFiles(x86)}" 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (-not (Test-Path -LiteralPath $vswhere -PathType Leaf)) { throw 'Missing vswhere.' }
    $vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if ($LASTEXITCODE -ne 0 -or -not $vs) { throw 'Missing x64 MSVC toolchain.' }
    $root = Join-Path $vs 'VC\Tools\MSVC'
    $tool = Get-ChildItem -LiteralPath $root -Directory | Sort-Object { [version]$_.Name } -Descending |
        ForEach-Object { Join-Path $_.FullName 'bin\Hostx64\x64\dumpbin.exe' } |
        Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
    if (-not $tool) { throw 'Missing dumpbin import checker.' }
    $report = & $tool /headers /imports $binary | Out-String
    if ($LASTEXITCODE -ne 0 -or $report -notmatch '(?im)^\s*8664 machine \(x64\)' -or $report -notmatch '(?im)^\s+[A-Z0-9_.-]+\.dll\s*$') {
        throw 'Could not confirm the x64 machine type and DLL imports.'
    }
    if ($report -match '(?im)^\s*(?:vcruntime[^ ]*|msvcp[^ ]*|msvcr[^ ]*|concrt[^ ]*|ucrtbase|api-ms-win-crt[^ ]*)\.dll\s*$') {
        throw 'WinPE EXE unexpectedly imports a dynamic Visual C++ runtime.'
    }
    $version = python -c 'import tomllib; print(tomllib.load(open("Cargo.toml","rb"))["package"]["version"])'
    if ($LASTEXITCODE -ne 0 -or $version -notmatch '^\d+\.\d+\.\d+$') { throw 'Could not read version.' }
    New-Item -ItemType Directory -Path $dest -Force | Out-Null
    $name = "NotepadCP-$version-winpe-x64.exe"
    Copy-Item -LiteralPath $binary -Destination (Join-Path $dest $name) -ErrorAction Stop
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $dest $name)).Hash.ToLowerInvariant()
    Set-Content -Encoding ascii -LiteralPath (Join-Path $dest 'SHA256SUMS') "$hash  $name"
} finally {
    $env:CARGO_TARGET_DIR = $oldTarget
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = $oldFlags
    Pop-Location
}
