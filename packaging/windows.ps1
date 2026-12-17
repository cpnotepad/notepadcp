[CmdletBinding()]
param(
    [string]$OutputDirectory,
    [ValidateSet('x86_64-pc-windows-msvc', 'x86_64-pc-windows-gnu')]
    [string]$Target = 'x86_64-pc-windows-msvc',
    [string]$MakeNsis,
    [switch]$SkipGuiSmoke,
    [switch]$SmokeInstaller
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Run this build and GUI smoke script on Windows.' }

function Invoke-CheckedNative([string]$File, [string[]]$ArgumentList) {
    & $File @ArgumentList
    if ($LASTEXITCODE -ne 0) { throw "$File exited with code $LASTEXITCODE." }
}

function Test-NotepadCPGui([string]$Binary, [string]$Scratch) {
    $fixture = Join-Path $Scratch 'notepadcp-smoke.txt'
    $config = Join-Path $Scratch 'config'
    New-Item -ItemType Directory -Path $config | Out-Null
    [IO.File]::WriteAllText($fixture, "NotepadCP Windows smoke fixture`r`n")
    $launch = New-Object System.Diagnostics.ProcessStartInfo
    $launch.FileName = $Binary
    $launch.WorkingDirectory = Split-Path -Parent $Binary
    $launch.Arguments = '"' + $fixture + '"'
    $launch.UseShellExecute = $false
    $launch.EnvironmentVariables['NOTEPADCP_CONFIG_DIR'] = $config
    $proc = [Diagnostics.Process]::Start($launch)
    if ($null -eq $proc) { throw 'NotepadCP process did not start.' }

    try {
        $deadline = [DateTime]::UtcNow.AddSeconds(30)
        do {
            Start-Sleep -Milliseconds 150
            $proc.Refresh()
            if ($proc.HasExited) { throw "NotepadCP exited before opening a window ($($proc.ExitCode))." }
            if ($proc.MainWindowHandle -ne [IntPtr]::Zero -and $proc.MainWindowTitle -like '*NotepadCP*') { break }
        } while ([DateTime]::UtcNow -lt $deadline)
        if ($proc.MainWindowHandle -eq [IntPtr]::Zero -or $proc.MainWindowTitle -notlike '*NotepadCP*') {
            throw 'No visible NotepadCP top-level window within 30 seconds.'
        }
        if (-not $proc.CloseMainWindow() -or -not $proc.WaitForExit(15000) -or $proc.ExitCode -ne 0) {
            throw 'NotepadCP did not close cleanly after WM_CLOSE.'
        }
        Write-Host 'Windows GUI smoke passed (isolated config, visible window, clean close).'
    } finally {
        # Only this exact Process object may be stopped on failure, never by name.
        if (-not $proc.HasExited) { $proc.Kill(); $null = $proc.WaitForExit(5000) }
        $proc.Dispose()
    }
}

# Only run an actual install on a fresh, GitHub-hosted VM. The regular local
# build never touches an existing installation or the user's default profile.
function Test-NotepadCPInstaller([string]$Setup, [string]$Expected, [string]$Scratch) {
    if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
        throw 'Installer smoke requires a disposable GitHub-hosted Windows runner.'
    }
    $root = Join-Path $env:LOCALAPPDATA 'Programs\NotepadCP'
    $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\NotepadCP'
    if ((Test-Path -LiteralPath $root) -or (Test-Path -LiteralPath $key)) {
        throw 'An existing NotepadCP installation was detected; leaving it untouched.'
    }
    $binary = Join-Path $root 'NotepadCP.exe'
    $marker = Join-Path $root '.notepadcp-package'
    $un = Join-Path $root 'Uninstall.exe'
    $sentinel = Join-Path $root 'preserve-for-test.txt'
    $expectedHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $Expected).Hash
    foreach ($pass in 1,2) {
        $proc = Start-Process -FilePath $Setup -ArgumentList '/S' -Wait -PassThru
        if ($proc.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $marker -PathType Leaf) -or
            -not (Test-Path -LiteralPath $un -PathType Leaf) -or
            -not (Test-Path -LiteralPath $key) -or
            (Get-FileHash -Algorithm SHA256 -LiteralPath $binary).Hash -ne $expectedHash) {
            throw "Installer pass $pass did not install the expected application."
        }
        if ($pass -eq 1) {
            [IO.File]::WriteAllText($sentinel, 'unrelated-file')
        } elseif ([IO.File]::ReadAllText($sentinel) -ne 'unrelated-file') {
            throw 'Reinstall changed an unrelated file.'
        }
    }
    [IO.Directory]::CreateDirectory($Scratch) | Out-Null
    Test-NotepadCPGui $binary $Scratch
    $proc = Start-Process -FilePath $un -ArgumentList '/S' -Wait -PassThru
    if ($proc.ExitCode -ne 0) { throw "Uninstaller exited with code $($proc.ExitCode)." }
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    do {
        if (-not (Test-Path -LiteralPath $binary) -and -not (Test-Path -LiteralPath $marker) -and
            -not (Test-Path -LiteralPath $key)) { break }
        Start-Sleep -Milliseconds 150
    } while ([DateTime]::UtcNow -lt $deadline)
    if ((Test-Path -LiteralPath $binary) -or (Test-Path -LiteralPath $marker) -or
        (Test-Path -LiteralPath $key) -or [IO.File]::ReadAllText($sentinel) -ne 'unrelated-file') {
        throw 'Uninstall did not remove owned files or did not preserve the unrelated fixture.'
    }
    Write-Host 'Windows installer smoke passed (install, same-version reinstall, launch, uninstall and preserve unrelated file).'
}

$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $OutputDirectory) { $OutputDirectory = Join-Path $repo 'dist' }
$OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
if (-not $MakeNsis) {
    $discovered = Get-Command makensis.exe -CommandType Application -ErrorAction SilentlyContinue
    if ($discovered) { $MakeNsis = $discovered.Source }
    else {
        foreach ($folder in @(${env:ProgramFiles(x86)}, $env:ProgramFiles)) {
            if (-not $folder) { continue }
            $candidate = Join-Path $folder 'NSIS\makensis.exe'
            if (Test-Path -LiteralPath $candidate -PathType Leaf) { $MakeNsis = $candidate; break }
        }
    }
}
if ($MakeNsis) { $MakeNsis = (Get-Command $MakeNsis -CommandType Application -ErrorAction Stop).Source }

$work = Join-Path ([IO.Path]::GetTempPath()) ('NotepadCP-package-' + [Guid]::NewGuid().ToString('N'))
$stage = Join-Path $work 'payload'
Push-Location -LiteralPath $repo
try {
    $metadataText = & cargo metadata --format-version 1 --no-deps --locked
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed.' }
    $meta = ($metadataText -join "`n") | ConvertFrom-Json
    $package = @($meta.packages | Where-Object {
        $_.name -ceq 'notepadcp' -and $_.manifest_path -eq (Join-Path $repo 'Cargo.toml')
    })
    if ($package.Count -ne 1) { throw 'Could not locate the root notepadcp package.' }
    $version = $package[0].version
    if ($version -notmatch '^\d+\.\d+\.\d+([.-][A-Za-z0-9.-]+)?$') { throw 'Unsupported package version.' }

    Invoke-CheckedNative cargo @('test', '--workspace', '--locked')
    Invoke-CheckedNative cargo @('build', '--release', '--locked', '--target', $Target, '--bin', 'NotepadCP')

    $binary = Join-Path $meta.target_directory "$Target\release\NotepadCP.exe"
    if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) { throw "Built executable not found: $binary" }
    New-Item -ItemType Directory -Path $stage | Out-Null
    Copy-Item -LiteralPath $binary -Destination $stage
    foreach ($path in @('LICENSE', 'README.md', 'README.zh-CN.md', 'licenses', 'plugins')) {
        Copy-Item -LiteralPath (Join-Path $repo $path) -Destination $stage -Recurse
    }
    if (-not (Test-Path -LiteralPath (Join-Path $stage 'plugins\notepadcp-text-tools.json') -PathType Leaf)) {
        throw 'Missing required bundled text-tools plugin manifest.'
    }
    New-Item -ItemType Directory -Path (Join-Path $stage 'docs') | Out-Null
    foreach ($doc in @('BUILD.md','USAGE.md','USAGE.zh-CN.md','plugins.md','plugin-porting.md','compatibility.md','preferences-matrix.md')) {
        Copy-Item -LiteralPath (Join-Path (Join-Path $repo 'docs') $doc) -Destination (Join-Path $stage 'docs')
    }
    if (-not $SkipGuiSmoke) { Test-NotepadCPGui (Join-Path $stage 'NotepadCP.exe') $work }

    $prefix = "NotepadCP-$version-windows-x64"
    $zip = "$prefix.zip"
    $setup = "$prefix-setup.exe"
    $hashes = 'SHA256SUMS'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory($stage, (Join-Path $work $zip))
    $artifacts = @($zip)
    if ($MakeNsis) {
        $icon = Join-Path $repo 'assets\NotepadCP.ico'
        $setupPath = Join-Path $work $setup
        if (-not (Test-Path -LiteralPath (Join-Path $stage 'NotepadCP.exe') -PathType Leaf)) { throw 'NSIS staged application missing.' }
        Invoke-CheckedNative $MakeNsis @('/WX', '/V3', '/INPUTCHARSET', 'UTF8', "/DPAYLOAD=$stage", "/DOUTPUT=$setupPath", "/DVERSION=$version", "/DICON=$icon", (Join-Path $PSScriptRoot 'installer.nsi'))
        if (-not (Test-Path -LiteralPath $setupPath -PathType Leaf)) { throw 'NSIS returned success but no installer was produced.' }
        if ($SmokeInstaller) { Test-NotepadCPInstaller $setupPath (Join-Path $stage 'NotepadCP.exe') (Join-Path $work 'installer-smoke') }
        $artifacts += $setup
    } else {
        if ($SmokeInstaller) { throw 'Installer smoke requires Unicode NSIS.' }
        Write-Warning 'Official Unicode NSIS was not found. Generated only the portable ZIP. Install NSIS or supply -MakeNsis to also build setup.exe.'
        if (Test-Path -LiteralPath (Join-Path $OutputDirectory $setup)) {
            throw 'A previous setup.exe exists in this destination. Use a fresh output directory or rebuild with NSIS.'
        }
    }
    $checksums = foreach ($name in $artifacts) {
        $hash = Get-FileHash -LiteralPath (Join-Path $work $name) -Algorithm SHA256
        $hash.Hash.ToLowerInvariant() + '  ' + $name
    }
    [IO.File]::WriteAllLines((Join-Path $work $hashes), [string[]]$checksums, [Text.Encoding]::ASCII)
    New-Item -ItemType Directory -Force -Path $OutputDirectory | Out-Null
    foreach ($name in ($artifacts + $hashes)) {
        Copy-Item -LiteralPath (Join-Path $work $name) -Destination (Join-Path $OutputDirectory $name) -Force
    }
    Write-Host "Built Windows x64 artifacts and SHA256SUMS in $OutputDirectory"
} finally {
    Pop-Location
    if (Test-Path -LiteralPath $work) { Remove-Item -LiteralPath $work -Recurse -Force }
}
