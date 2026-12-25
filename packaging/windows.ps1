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

if (-not ('NcpSmoke.NativeWindow' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

namespace NcpSmoke {
    public static class NativeWindow {
        [DllImport("user32.dll", ExactSpelling = true)]
        public static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);

        [DllImport("user32.dll", ExactSpelling = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        public static extern bool IsWindowVisible(IntPtr window);

        [DllImport("user32.dll", ExactSpelling = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        public static extern bool IsWindowEnabled(IntPtr window);


        private delegate bool EnumWindowProc(IntPtr window, IntPtr parameter);
        [DllImport("user32.dll", ExactSpelling = true)]
        private static extern bool EnumWindows(EnumWindowProc callback, IntPtr parameter);
        [DllImport("user32.dll", ExactSpelling = true)]
        private static extern bool EnumChildWindows(IntPtr parent, EnumWindowProc callback, IntPtr parameter);
        [DllImport("user32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        private static extern int GetClassNameW(IntPtr window, System.Text.StringBuilder name, int capacity);
        [DllImport("user32.dll", EntryPoint = "SendMessageTimeoutW", CharSet = CharSet.Unicode, ExactSpelling = true)]
        private static extern IntPtr SendTextTimeout(IntPtr window, uint message, UIntPtr wParam,
            System.Text.StringBuilder text, uint flags, uint timeout, out UIntPtr result);
        [DllImport("user32.dll", EntryPoint = "SendMessageTimeoutW", ExactSpelling = true)]
        private static extern IntPtr SendTimeout(IntPtr window, uint message, UIntPtr wParam,
            IntPtr lParam, uint flags, uint timeout, out UIntPtr result);

        public static IntPtr FindSetupControl(uint processId, string className, string[] labels) {
            IntPtr found = IntPtr.Zero;
            EnumWindows((parent, unused) => {
                uint owner;
                GetWindowThreadProcessId(parent, out owner);
                if (owner != processId || !IsWindowVisible(parent) || !IsWindowEnabled(parent)) return true;
                EnumChildWindows(parent, (child, ignored) => {
                    if (!IsWindowVisible(child) || !IsWindowEnabled(child)) return true;
                    var kind = new System.Text.StringBuilder(64);
                    GetClassNameW(child, kind, kind.Capacity);
                    if (!String.Equals(kind.ToString(), className, StringComparison.OrdinalIgnoreCase)) return true;
                    var text = new System.Text.StringBuilder(512);
                    UIntPtr result;
                    if (SendTextTimeout(child, 0x000D, (UIntPtr)(uint)text.Capacity, text, 2, 1000, out result) == IntPtr.Zero) return true;
                    foreach (var label in labels) {
                        if (String.Equals(text.ToString(), label, StringComparison.Ordinal)) {
                            found = child;
                            return false;
                        }
                    }
                    return true;
                }, IntPtr.Zero);
                return found == IntPtr.Zero;
            }, IntPtr.Zero);
            return found;
        }

        [DllImport("user32.dll", EntryPoint = "SendMessageTimeoutW", CharSet = CharSet.Unicode, ExactSpelling = true)]
        private static extern IntPtr SetTextTimeout(IntPtr window, uint message, UIntPtr wParam,
            string text, uint flags, uint timeout, out UIntPtr result);
        public static bool SetEditText(IntPtr window, string text) {
            UIntPtr result;
            return SetTextTimeout(window, 0x000C, UIntPtr.Zero, text, 2, 2000, out result) != IntPtr.Zero && result != UIntPtr.Zero;
        }
        public static bool PostClick(IntPtr window) {
            return PostMessageW(window, 0x00F5, UIntPtr.Zero, IntPtr.Zero);
        }
        public static bool ClickSetupControl(IntPtr window) {
            UIntPtr result;
            return SendTimeout(window, 0x00F5, UIntPtr.Zero, IntPtr.Zero, 2, 3000, out result) != IntPtr.Zero;
        }

        public static int SetupCheckState(IntPtr window) {
            UIntPtr result;
            if (SendTimeout(window, 0x00F0, UIntPtr.Zero, IntPtr.Zero, 2, 1000, out result) == IntPtr.Zero) return -1;
            return (int)result.ToUInt32();
        }

        [DllImport("user32.dll", ExactSpelling = true, SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool PostMessageW(IntPtr window, uint message, UIntPtr wParam, IntPtr lParam);

        public static int RequestClose(IntPtr window) {
            const uint WM_CLOSE = 0x0010;
            if (PostMessageW(window, WM_CLOSE, UIntPtr.Zero, IntPtr.Zero)) return 0;
            int error = Marshal.GetLastWin32Error();
            return error != 0 ? error : 1;
        }
    }
}
'@
}

function Test-NotepadCPWindowOwner([IntPtr]$Window, [uint32]$ProcessId) {
    [uint32]$owner = 0
    return ($Window -ne [IntPtr]::Zero -and
        [NcpSmoke.NativeWindow]::GetWindowThreadProcessId($Window, [ref]$owner) -ne 0 -and
        $owner -eq $ProcessId -and [NcpSmoke.NativeWindow]::IsWindowVisible($Window))
}

function Start-NotepadCPSmokeEditor([string]$Binary, [string]$Profile, [string]$Fixture) {
    [IO.Directory]::CreateDirectory($Profile) | Out-Null
    $launch = New-Object System.Diagnostics.ProcessStartInfo
    $launch.FileName = $Binary
    $launch.WorkingDirectory = Split-Path -Parent $Binary
    if ($Fixture) {
        $launch.ArgumentList.Add('--')
        $launch.ArgumentList.Add($Fixture)
    }
    $launch.UseShellExecute = $false
    $launch.EnvironmentVariables['NOTEPADCP_CONFIG_DIR'] = $Profile
    $proc = [Diagnostics.Process]::Start($launch)
    if ($null -eq $proc) { throw 'NotepadCP process did not start.' }
    return $proc
}

function Wait-NotepadCPWindow([Diagnostics.Process]$Process, [string]$ExpectedTitle = '') {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $lastTitle = ''
    do {
        $Process.Refresh()
        if ($Process.HasExited) {
            throw "NotepadCP exited before opening a window (exit code $($Process.ExitCode))."
        }
        $window = $Process.MainWindowHandle
        # A path-specific case must wait for that document, not a temporary
        # untitled window or CPUI's initial title.
        $lastTitle = $Process.MainWindowTitle
        $titleReady = if ($ExpectedTitle) { $lastTitle -ceq $ExpectedTitle } else { $lastTitle -like '* - NotepadCP' }
        if ($titleReady -and (Test-NotepadCPWindowOwner $window $Process.Id)) {
            return $window
        }
        Start-Sleep -Milliseconds 100
    } while ($clock.Elapsed.TotalSeconds -lt 30)
    if ($ExpectedTitle) {
        throw "NotepadCP did not open the requested document within 30 seconds. Expected [$ExpectedTitle], observed [$lastTitle]."
    }
    throw "NotepadCP PID $($Process.Id) had no visible, initialized editor window within 30 seconds."
}

function Send-NotepadCPClose([Diagnostics.Process]$Process, [IntPtr]$Window) {
    $Process.Refresh()
    if ($Process.HasExited -or -not (Test-NotepadCPWindowOwner $Window $Process.Id)) {
        throw "NotepadCP PID $($Process.Id) no longer owns the visible smoke-test window."
    }
    if (-not [NcpSmoke.NativeWindow]::IsWindowEnabled($Window)) {
        throw "NotepadCP PID $($Process.Id) window is disabled; an unexpected modal may be open."
    }
    $closeError = [NcpSmoke.NativeWindow]::RequestClose($Window)
    if ($closeError -ne 0) {
        throw "Cannot post WM_CLOSE to NotepadCP PID $($Process.Id): Win32 error $closeError."
    }
}

function Wait-NotepadCPNormalExit([Diagnostics.Process]$Process, [string]$Profile) {
    if (-not $Process.WaitForExit(12000)) {
        throw "NotepadCP PID $($Process.Id) did not exit within 12 seconds after accepting WM_CLOSE."
    }
    if ($Process.ExitCode -ne 0) { throw "NotepadCP exited with code $($Process.ExitCode)." }
    $preferences = Join-Path $Profile 'preferences.json'
    if (-not (Test-Path -LiteralPath $preferences -PathType Leaf)) {
        throw 'NotepadCP exited without saving the isolated profile.'
    }
    $saved = Get-Content -LiteralPath $preferences -Raw | ConvertFrom-Json -ErrorAction Stop
    if ($null -eq $saved -or $null -eq $saved.PSObject.Properties['line_gap']) {
        throw 'NotepadCP exited without writing a valid preferences object.'
    }
}

function Remove-NotepadCPSmokeProcess([Diagnostics.Process]$Process, [IntPtr]$Window) {
    try {
        if (-not $Process.HasExited -and $Window -eq [IntPtr]::Zero) {
            $Process.Refresh()
            $Window = $Process.MainWindowHandle
        }
        if (-not $Process.HasExited -and (Test-NotepadCPWindowOwner $Window $Process.Id)) {
            Send-NotepadCPClose $Process $Window
            if (-not $Process.WaitForExit(5000)) {
                Write-Warning "NotepadCP smoke-test PID $($Process.Id) did not exit during cleanup."
            }
        }
    } catch { Write-Warning "NotepadCP smoke-test cleanup: $_" }
    finally { $Process.Dispose() }
}

function Test-NotepadCPGui([string]$Binary, [string]$Scratch) {
    [IO.Directory]::CreateDirectory($Scratch) | Out-Null
    $fixtureName = ([string][char]0x4e2d) + ([string][char]0x6587) + ' smoke file.txt'
    $fixture = Join-Path $Scratch $fixtureName
    $fixtureText = 'NotepadCP Windows smoke fixture' + [Environment]::NewLine
    [IO.File]::WriteAllText($fixture, $fixtureText)
    $fixture = (Resolve-Path -LiteralPath $fixture -ErrorAction Stop).ProviderPath
    # The clean profile shows the complete, friendly Windows path by default.
    $documentTitle = "$fixture - NotepadCP"
    foreach ($kind in @('blank', 'document')) {
        $profile = Join-Path $Scratch "gui-$kind"
        $file = if ($kind -eq 'document') { $fixture } else { '' }
        $proc = Start-NotepadCPSmokeEditor $Binary $profile $file
        $window = [IntPtr]::Zero
        try {
            $expectedTitle = if ($kind -eq 'document') { $documentTitle } else { '' }
            $window = Wait-NotepadCPWindow $proc $expectedTitle
            Send-NotepadCPClose $proc $window
            Wait-NotepadCPNormalExit $proc $profile
            Write-Host "Windows GUI smoke passed ($kind window, isolated profile, normal WM_CLOSE)."
        } finally { Remove-NotepadCPSmokeProcess $proc $window }
    }
    if ([IO.File]::ReadAllText($fixture) -cne $fixtureText) {
        throw 'Closing a clean document changed the on-disk file.'
    }
}

function Get-NotepadCPInstallationState([string]$Root, [string]$Registration) {
    # Everything here belongs to the test's disposable installation.
    $files = @(Get-ChildItem -LiteralPath $Root -Force -Recurse | Sort-Object FullName | ForEach-Object {
        $path = [IO.Path]::GetRelativePath($Root, $_.FullName)
        if ($_.PSIsContainer) { "D $path" }
        else { "F $path $((Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash)" }
    })
    $key = Get-Item -LiteralPath $Registration
    try {
        $values = @($key.GetValueNames() | Sort-Object | ForEach-Object {
            [pscustomobject]@{ name = $_; kind = [string]$key.GetValueKind($_); value = $key.GetValue($_) }
        })
    } finally { $key.Dispose() }
    $shortcuts = @(Get-NotepadCPOwnedShortcuts | ForEach-Object {
        $sha = if (Test-Path -LiteralPath $_ -PathType Leaf) { (Get-FileHash -Algorithm SHA256 -LiteralPath $_).Hash } else { '' }
        [pscustomobject]@{ path = $_; hash = $sha }
    })
    return (ConvertTo-Json -InputObject ([pscustomobject]@{ files = $files; values = $values; shortcuts = $shortcuts }) -Depth 8 -Compress)
}


function Wait-NotepadCPSetupControl([Diagnostics.Process]$Process, [string]$ClassName, [string[]]$Labels) {
    Write-Host "Setup smoke PID $($Process.Id): waiting for $ClassName [$($Labels -join ', ')]."
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $Process.Refresh()
        if ($Process.HasExited) { throw "Setup exited before revealing [$($Labels -join ', ')] (code $($Process.ExitCode))." }
        $control = [NcpSmoke.NativeWindow]::FindSetupControl([uint32]$Process.Id, $ClassName, $Labels)
        if ($control -ne [IntPtr]::Zero) { return $control }
        Start-Sleep -Milliseconds 100
    } while ($clock.Elapsed.TotalSeconds -lt 40)
    # Only inspect the disposable setup process. Surface its known initialization
    # errors without dumping arbitrary window contents or other applications.
    $knownFailures = @(
        'The target folder is not a recognized NotepadCP installation. Existing files were not changed.',
        'Another NotepadCP setup is running. Try again when it finishes.'
    )
    foreach ($known in $knownFailures) {
        if ([NcpSmoke.NativeWindow]::FindSetupControl([uint32]$Process.Id, 'Static', @($known)) -ne [IntPtr]::Zero) {
            throw "Setup PID $($Process.Id) displayed an initialization error: $known"
        }
    }
    throw "Setup PID $($Process.Id) did not reveal a visible enabled $ClassName [$($Labels -join ', ')] within 40 seconds."
}

# nsDialogs::CreateControl resolves the logical LINK to an owner-drawn Win32
# BUTTON. Match the real HWND and its exact localized text, not a SysLink.
function Wait-NotepadCPSetupLink([Diagnostics.Process]$Process, [string[]]$Labels) {
    return Wait-NotepadCPSetupControl $Process 'Button' $Labels
}

function Close-NotepadCPSmokeSetup([Diagnostics.Process]$Process) {
    # This is the Process returned by Start-Process in the isolated test. Do
    # not find or signal anything by name, or terminate an entire process tree.
    try {
        if (!$Process.HasExited) {
            [void]$Process.CloseMainWindow()
            if (!$Process.WaitForExit(2000)) {
                try { $Process.Kill() } catch [InvalidOperationException] { if (!$Process.HasExited) { throw } }
                if (!$Process.WaitForExit(3000)) { throw "Test setup PID $($Process.Id) is still running." }
            }
        }
    } finally { $Process.Dispose() }
}

function Invoke-NotepadCPSmokeCleanup {
    [CmdletBinding()]
    param($PrimaryFailure, [scriptblock]$Cleanup)
    try { & $Cleanup } catch {
        if ($null -eq $PrimaryFailure) { throw }
        Write-Warning "Secondary smoke cleanup error: $($_.Exception.Message). Initial failure: $($PrimaryFailure.Exception.Message)"
    }
}

# Invoked only after Test-NotepadCPInstaller verifies a blank hosted VM.
function Test-NotepadCPDirectoryPicker([string]$Setup, [string]$Expected, [string]$Scratch, [string]$Registration, [string]$DefaultRoot) {
    $parent = Join-Path $Scratch 'Folder selection 中文'
    $dest = Join-Path $parent 'NotepadCP'
    $draft = Join-Path $parent 'manual-draft'
    $null = New-Item -ItemType Directory -Path $parent -Force
    if (Test-Path -LiteralPath $dest) { throw 'Custom smoke destination exists.' }
    $p = Start-Process -FilePath $Setup -PassThru
    $pickerFailure = $null
    try {
        $options = Wait-NotepadCPSetupLink $p @('Options  +','自定义选项  +')
        [void][NcpSmoke.NativeWindow]::ClickSetupControl($options)
        $path = Wait-NotepadCPSetupControl $p 'Edit' @($DefaultRoot)
        if (-not [NcpSmoke.NativeWindow]::SetEditText($path,$draft)) { throw 'Could not type folder draft.' }
        $browse = Wait-NotepadCPSetupControl $p 'Button' @('Browse…','浏览…')
        # The native chooser is modal, post instead of blocking on BM_CLICK.
        if (-not [NcpSmoke.NativeWindow]::PostClick($browse)) { throw 'Browse click failed.' }
        $cancel = Wait-NotepadCPSetupControl $p 'Button' @('Cancel','取消','&Cancel','取消(&C)')
        [void][NcpSmoke.NativeWindow]::ClickSetupControl($cancel)
        $null = Wait-NotepadCPSetupControl $p 'Edit' @($draft)
        if (-not [NcpSmoke.NativeWindow]::PostClick($browse)) { throw 'Second browse click failed.' }
        $ok = Wait-NotepadCPSetupControl $p 'Button' @('OK','确定','&OK','确定(&O)')
        [void][NcpSmoke.NativeWindow]::ClickSetupControl($ok)
        $null = Wait-NotepadCPSetupControl $p 'Edit' @($dest)
        $collapse = Wait-NotepadCPSetupLink $p @('Options  −','收起选项  −')
        [void][NcpSmoke.NativeWindow]::ClickSetupControl($collapse)
        if ([NcpSmoke.NativeWindow]::FindSetupControl($p.Id,'Button',@('Browse…','浏览…')) -ne [IntPtr]::Zero) {
            throw 'Browse remained visible while options were collapsed.'
        }
        $install = Wait-NotepadCPSetupControl $p 'Button' @('Install now','立即安装')
        [void][NcpSmoke.NativeWindow]::ClickSetupControl($install)
        $box = Wait-NotepadCPSetupControl $p 'Button' @('Create a desktop shortcut','创建桌面快捷方式')
        [void][NcpSmoke.NativeWindow]::ClickSetupControl($box)
        $run = Wait-NotepadCPSetupControl $p 'Button' @('Run NotepadCP now','立即运行 NotepadCP')
        [void][NcpSmoke.NativeWindow]::ClickSetupControl($run)
        if ([NcpSmoke.NativeWindow]::SetupCheckState($run) -ne 0) { throw 'Could not clear immediate-run choice.' }
        $done = Wait-NotepadCPSetupControl $p 'Button' @('Done','完成')
        [void][NcpSmoke.NativeWindow]::ClickSetupControl($done)
        if (-not $p.WaitForExit(15000) -or $p.ExitCode -ne 0) { throw 'Custom install did not finish.' }
    } catch { $pickerFailure = $_; throw } finally {
        Invoke-NotepadCPSmokeCleanup $pickerFailure { Close-NotepadCPSmokeSetup $p }
    }
    $binary = Join-Path $dest 'NotepadCP.exe'
    if ((Test-Path -LiteralPath $DefaultRoot) -or
        (Get-ItemProperty -LiteralPath $Registration).InstallLocation -ine $dest -or
        (Get-FileHash -LiteralPath $binary).Hash -ne (Get-FileHash -LiteralPath $Expected).Hash) {
        throw 'Custom folder, receipt or installed EXE mismatch.'
    }
    $again = Start-Process -FilePath $Setup -ArgumentList '/S' -Wait -PassThru
    if ($again.ExitCode -ne 0 -or (Test-Path -LiteralPath $DefaultRoot)) { throw 'Upgrade lost the custom folder.' }
    $sentinel = Join-Path $dest 'keep-me.txt'
    [IO.File]::WriteAllText($sentinel,'not package data')
    $un = Join-Path $dest 'Uninstall.exe'
    $null = Start-Process -FilePath $un -ArgumentList '/S' -Wait -PassThru
    $limit = [DateTime]::UtcNow.AddSeconds(12)
    while ((Test-Path -LiteralPath $Registration) -and [DateTime]::UtcNow -lt $limit) { Start-Sleep -Milliseconds 100 }
    if ((Test-Path -LiteralPath $Registration) -or (Test-Path -LiteralPath $binary) -or
        [IO.File]::ReadAllText($sentinel) -cne 'not package data') { throw 'Custom uninstall failed its ownership checks.' }
    Write-Host 'Fresh interactive folder picker cancel/confirm, custom install, pinned upgrade and owned uninstall passed.'
}

function Get-NotepadCPDesktopShortcut {
    return (Join-Path ([Environment]::GetFolderPath([Environment+SpecialFolder]::DesktopDirectory)) 'NotepadCP.lnk')
}

function Test-NotepadCPShortcutChoice(
    [string]$Setup, [string]$Binary, [string]$Registration,
    [ValidateSet('checked','unchecked','closed','collision')] [string]$Choice,
    [bool]$RunEditor = $false
) {
    # Caller is the disposable hosted-runner installer smoke. The interaction
    # is with the actual native setup controls, not an emulated NSIS script.
    $desktop = Get-NotepadCPDesktopShortcut
    $oldHash = if (Test-Path -LiteralPath $desktop -PathType Leaf) {
        (Get-FileHash -Algorithm SHA256 -LiteralPath $desktop).Hash
    } else { '' }
    $process = Start-Process -FilePath $Setup -PassThru
    $choiceFailure = $null
    try {
        $install = Wait-NotepadCPSetupControl $process 'Button' @('Install now','立即安装')
        if (-not [NcpSmoke.NativeWindow]::ClickSetupControl($install)) { throw 'Unable to click Install now.' }
        $choiceBox = Wait-NotepadCPSetupControl $process 'Button' @('Create a desktop shortcut','创建桌面快捷方式')
        $runBox = Wait-NotepadCPSetupControl $process 'Button' @('Run NotepadCP now','立即运行 NotepadCP')
        $done = Wait-NotepadCPSetupControl $process 'Button' @('Done','完成')
        if ([NcpSmoke.NativeWindow]::SetupCheckState($runBox) -ne 1) {
            throw 'The completion-page run checkbox is not checked by default.'
        }
        if (!$RunEditor) {
            if (-not [NcpSmoke.NativeWindow]::ClickSetupControl($runBox) -or
                [NcpSmoke.NativeWindow]::SetupCheckState($runBox) -ne 0) {
                throw 'Unable to clear the immediate-run checkbox.'
            }
        }
        if ([NcpSmoke.NativeWindow]::SetupCheckState($choiceBox) -ne 1) {
            throw 'The completion-page desktop shortcut checkbox is not checked by default.'
        }
        $beforeFinish = if (Test-Path -LiteralPath $desktop -PathType Leaf) {
            (Get-FileHash -Algorithm SHA256 -LiteralPath $desktop).Hash
        } else { '' }
        if ($beforeFinish -cne $oldHash) { throw 'Setup changed the desktop shortcut before completion.' }
        if ($Choice -eq 'unchecked') {
            if (-not [NcpSmoke.NativeWindow]::ClickSetupControl($choiceBox) -or
                [NcpSmoke.NativeWindow]::SetupCheckState($choiceBox) -ne 0) {
                throw 'Unable to clear the native completion checkbox.'
            }
        }
        $finish = if ($Choice -eq 'closed') {
            Wait-NotepadCPSetupLink $process @('Close setup','关闭安装器')
        } else { $done }
        $elevated = ([Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
        $expectLaunch = $RunEditor -and $Choice -ne 'closed' -and !$elevated
        if (-not [NcpSmoke.NativeWindow]::PostClick($finish)) { throw "Unable to finish setup ($Choice)." }
        if ($RunEditor -and $Choice -ne 'closed' -and $elevated) {
            $warning = Wait-NotepadCPSetupControl $process 'Static' @(
                'NotepadCP was installed, but could not be started safely. Open NotepadCP from the Start menu.',
                'NotepadCP 已安装，但未能安全启动。请从开始菜单打开 NotepadCP。')
            $ok = Wait-NotepadCPSetupControl $process 'Button' @('OK','确定')
            [void][NcpSmoke.NativeWindow]::ClickSetupControl($ok)
        }
        if (-not $process.WaitForExit(15000)) { throw "Setup did not finish ($Choice)." }
        if ($process.ExitCode -ne 0) { throw "Setup failed ($Choice): exit $($process.ExitCode)." }
        $after = if (Test-Path -LiteralPath $desktop -PathType Leaf) {
            (Get-FileHash -Algorithm SHA256 -LiteralPath $desktop).Hash
        } else { '' }
        $registrationKey = Get-Item -LiteralPath $Registration
        try { $owner = $registrationKey.GetValue('DesktopShortcut',0) }
        finally { $registrationKey.Dispose() }
        if ($Choice -eq 'checked' -and !$oldHash) {
            if (!$after -or $owner -ne 1) { throw 'Checked completion did not create and register the shortcut.' }
            $shell = New-Object -ComObject WScript.Shell
            try {
                $link = $shell.CreateShortcut($desktop)
                try {
                    if ($link.TargetPath -ine $Binary -or $link.Arguments -cne '--' -or
                        $link.WorkingDirectory -ine (Split-Path -Parent $Binary)) {
                        throw 'Created desktop shortcut target, arguments or working directory is incorrect.'
                    }
                } finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($link) }
            } finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($shell) }
        } elseif ($after -cne $oldHash) {
            throw "Shortcut was created, replaced or deleted for $Choice."
        } elseif ($Choice -eq 'collision' -and $owner -ne 0) {
            throw 'Setup claimed ownership of an existing foreign link.'
        } elseif (!$oldHash -and $owner -ne 0) {
            throw "Setup registered shortcut ownership without creating a link ($Choice)."
        }
        $limit = [DateTime]::UtcNow.AddSeconds(5)
        do {
            $launched = @(Get-Process -Name NotepadCP -ErrorAction SilentlyContinue | Where-Object { $_.Path -ieq $Binary })
            if ($launched.Count -gt 0) { break }
            Start-Sleep -Milliseconds 100
        } while ([DateTime]::UtcNow -lt $limit)
        if ($expectLaunch) {
            if ($launched.Count -ne 1) { throw 'Checked immediate-run did not start exactly one installed executable.' }
            $window = Wait-NotepadCPWindow $launched[0]
            [void][NcpSmoke.NativeWindow]::RequestClose($window)
            if (-not $launched[0].WaitForExit(10000)) { throw 'Launched editor did not close.' }
        } elseif ($launched.Count -ne 0) { throw 'Unchecked, closed or elevated setup unexpectedly launched the editor.' }
        Write-Host "Installer completion smoke passed ($Choice; Run=$RunEditor; Elevated=$elevated)."
    } catch { $choiceFailure = $_; throw } finally {
        Invoke-NotepadCPSmokeCleanup $choiceFailure { Close-NotepadCPSmokeSetup $process }
        Invoke-NotepadCPSmokeCleanup $choiceFailure {
            # Only editor processes at this disposable VM's verified installed path.
            foreach ($left in @(Get-Process -Name NotepadCP -ErrorAction SilentlyContinue | Where-Object { $_.Path -ieq $Binary })) {
                try {
                    [void]$left.CloseMainWindow()
                    if (!$left.WaitForExit(3000) -and !$left.HasExited) {
                        $left.Kill()
                        if (!$left.WaitForExit(3000)) { throw "Launched editor PID $($left.Id) is still running." }
                    }
                } finally { $left.Dispose() }
            }
        }
    }
}

function Get-NotepadCPOwnedShortcuts {
    $menu = [Environment]::GetFolderPath([Environment+SpecialFolder]::Programs)
    return @(
        (Join-Path $menu 'NotepadCP\NotepadCP.lnk'),
        (Join-Path $menu 'NotepadCP\Uninstall NotepadCP.lnk'),
        (Get-NotepadCPDesktopShortcut)
    )
}

function Invoke-NotepadCPUninstallerCore([string]$Uninstaller, [string]$Root, [string]$Scratch) {
    $dir = Join-Path $Scratch ('uninstaller verifier ' + [Guid]::NewGuid().ToString('N'))
    [IO.Directory]::CreateDirectory($dir) | Out-Null
    $copy = Join-Path $dir 'Uninstall.exe'
    Copy-Item -LiteralPath $Uninstaller -Destination $copy
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $copy).Hash -ne
        (Get-FileHash -Algorithm SHA256 -LiteralPath $Uninstaller).Hash) {
        throw 'The uninstaller verifier copy is not the installed executable.'
    }

    # NSIS normally self-copies and starts a new process. With _?= it runs
    # the installed uninstaller code in this exact process and reports its
    # exit code. Run an identical scratch copy so the real installed file is
    # not locked. NSIS requires the directory last and unquoted, even with spaces.
    $launch = New-Object System.Diagnostics.ProcessStartInfo
    $launch.FileName = $copy
    $launch.WorkingDirectory = $dir
    $launch.Arguments = "/S _?=$Root"
    $launch.UseShellExecute = $false
    $process = [Diagnostics.Process]::Start($launch)
    if ($null -eq $process) { throw 'Could not start the uninstaller verification process.' }
    try {
        if (-not $process.WaitForExit(15000)) { throw 'The real NSIS uninstaller process did not finish.' }
        return $process.ExitCode
    } finally { $process.Dispose() }
}

function Assert-NotepadCPUninstallRefused([string]$Uninstaller, [string]$Root, [string]$Registration, [string]$Scratch) {
    $before = Get-NotepadCPInstallationState $Root $Registration
    # Check the normal user-facing entry point as a separate operation. Its
    # launcher's exit code is not the NSIS child's exit code.
    $launcher = Start-Process -FilePath $Uninstaller -ArgumentList '/S' -Wait -PassThru
    try {
        if ((Get-NotepadCPInstallationState $Root $Registration) -cne $before) {
            throw "The normal uninstaller changed files, Windows registration or shortcuts after refusal (launcher exit $($launcher.ExitCode))."
        }
    } finally { $launcher.Dispose() }
    $actual = Invoke-NotepadCPUninstallerCore $Uninstaller $Root $Scratch
    if ($actual -ne 1) { throw "The actual NSIS uninstaller did not explicitly refuse invalid ownership (exit $actual)." }
    if ((Get-NotepadCPInstallationState $Root $Registration) -cne $before) {
        throw 'The actual NSIS uninstaller changed files, registration or shortcuts after refusing ownership.'
    }
    Write-Host 'Uninstaller ownership refusal verified: launcher untouched; actual process exit 1 and all state unchanged.'
}

# Exercise the production and uninstaller path guard directly, without installing.
function Test-NotepadCPPathGuard([string]$Make, [string]$Work) {
    $area = Join-Path $Work 'path-guard-qa'
    $real = Join-Path $area 'real'
    $existing = Join-Path $real 'NotepadCP'
    $null = New-Item -ItemType Directory -Path $existing -Force
    $junction = Join-Path $area 'junction'
    $null = New-Item -ItemType Junction -Path $junction -Target $real
    $helper = Join-Path $Work 'NotepadCP-path-check.exe'
    Invoke-CheckedNative $Make @('/WX','/V2','/INPUTCHARSET','UTF8',"/DOUTPUT=$helper",(Join-Path $PSScriptRoot 'test-target-guard.nsi'))
    $checks = @(
        @{ label = 'existing directory'; path=$existing; code=0 },
        @{ label = 'missing parent and leaf'; path=(Join-Path $area 'fresh\nested\NotepadCP'); code=0 },
        @{ label = 'existing parent, missing leaf'; path=(Join-Path $area 'NotepadCP'); code=0 },
        @{ label = 'junction ancestor'; path=(Join-Path $junction 'NotepadCP'); code=2 },
        @{ label = 'root'; path=[IO.Path]::GetPathRoot($area); code=2 },
        @{ label = 'incorrect leaf'; path=$real; code=2 },
        @{ label = 'dot component'; path=("$real\..\NotepadCP"); code=2 },
        @{ label = 'DOS device component'; path=("$area\NUL\NotepadCP"); code=2 }
    )
    try {
        foreach ($check in $checks) {
            $psi = [Diagnostics.ProcessStartInfo]::new($helper)
            $psi.UseShellExecute=$false
            $psi.EnvironmentVariables['NOTEPADCP_QA_TARGET']=$check.path
            $probe = [Diagnostics.Process]::Start($psi)
            try {
                if (!$probe.WaitForExit(15000)) { throw "Path guard timed out: $($check.label)." }
                if ($probe.ExitCode -ne $check.code) { throw "Path guard failed: $($check.label), expected $($check.code), received $($probe.ExitCode)." }
            } finally { Close-NotepadCPSmokeSetup $probe }
        }
        if (Test-Path -LiteralPath (Join-Path $area 'fresh')) { throw 'The read-only path guard created a directory.' }
    } finally {
        # Delete the junction itself, not its target/subtree.
        [IO.Directory]::Delete($junction)
    }
    Write-Host 'Native NSIS path guard: valid existing/missing paths pass; alias, junction, device, root and wrong leaf are refused.'
}

# Only run an actual install on a fresh, GitHub-hosted VM. The regular local
# build never touches an existing installation or the user's default profile.
function Test-NotepadCPInstaller([string]$Setup, [string]$Expected, [string]$Scratch) {
    if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
        throw 'Installer smoke requires a disposable GitHub-hosted Windows runner.'
    }
    $root = Join-Path $env:LOCALAPPDATA 'Programs\NotepadCP'
    $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\NotepadCP'
    $openWith = 'HKCU:\Software\Classes\Applications\NotepadCP.exe'
    if ((Test-Path -LiteralPath $root) -or (Test-Path -LiteralPath $key) -or
        (Test-Path -LiteralPath $openWith)) {
        throw 'An existing NotepadCP installation was detected; leaving it untouched.'
    }
    $desktopShortcut = Get-NotepadCPDesktopShortcut
    if (Test-Path -LiteralPath $desktopShortcut) {
        throw 'Existing desktop shortcut found on the runner; leaving it untouched.'
    }
    $binary = Join-Path $root 'NotepadCP.exe'
    $marker = Join-Path $root '.notepadcp-package'
    $un = Join-Path $root 'Uninstall.exe'
    $sentinel = Join-Path $root 'preserve-for-test.txt'
    $customPlugin = Join-Path $root 'plugins\preserve-for-test.json'
    $customPluginText = '{"user_owned":"preserve this independent plugin file"}'
    $readme = Join-Path $root 'README.md'
    $owned = 'NotepadCP-Installer-v1'
    $expectedHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $Expected).Hash
    Test-NotepadCPDirectoryPicker $Setup $Expected $Scratch $key $root
    foreach ($pass in 1,2) {
        $proc = Start-Process -FilePath $Setup -ArgumentList '/S' -Wait -PassThru
        if ($proc.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $marker -PathType Leaf) -or
            -not (Test-Path -LiteralPath $un -PathType Leaf) -or
            -not (Test-Path -LiteralPath $key) -or
            (Get-FileHash -Algorithm SHA256 -LiteralPath $binary).Hash -ne $expectedHash -or
            [IO.File]::ReadAllText($marker, [Text.Encoding]::ASCII) -cne $owned) {
            throw "Installer pass $pass did not install the expected application."
        }
        if (@(Get-Process -Name NotepadCP -ErrorAction SilentlyContinue | Where-Object { $_.Path -ieq $binary }).Count -ne 0) { throw 'Unattended setup launched the editor.' }
        if (Test-Path -LiteralPath $desktopShortcut) {
            throw 'Unattended setup created a desktop shortcut without completion confirmation.'
        }
        $registered = Get-Item -LiteralPath (Join-Path $openWith 'shell\open\command')
        try {
            if ($registered.GetValue('') -cne ('"{0}" -- "%1"' -f $binary)) {
                throw 'Explorer Open with does not use the expected quoted file argument.'
            }
        } finally { $registered.Dispose() }
        $types = Get-Item -LiteralPath (Join-Path $openWith 'SupportedTypes')
        try {
            foreach ($ext in @('.txt', '.md', '.json')) {
                if ($types.GetValueNames() -notcontains $ext) { throw "Open with missing $ext." }
            }
        } finally { $types.Dispose() }
        foreach ($notice in @('LICENSE','licenses\Apache-2.0.txt','licenses\CPUI-NOTICE','licenses\THIRD-PARTY-NOTICES.txt','docs\licensing.md')) {
            $stagedNotice = Join-Path (Split-Path -Parent $Expected) $notice
            $installedNotice = Join-Path $root $notice
            if (-not (Test-Path -LiteralPath $installedNotice -PathType Leaf) -or
                (Get-FileHash -Algorithm SHA256 -LiteralPath $installedNotice).Hash -ne
                (Get-FileHash -Algorithm SHA256 -LiteralPath $stagedNotice).Hash) {
                throw "Installer pass $pass did not preserve the license file $notice."
            }
        }
        if ($pass -eq 1) {
            [IO.File]::WriteAllText($sentinel, 'unrelated-file')
            [IO.File]::WriteAllText($customPlugin, $customPluginText)
        } elseif ([IO.File]::ReadAllText($sentinel) -ne 'unrelated-file' -or
            [IO.File]::ReadAllText($customPlugin) -cne $customPluginText) {
            throw 'Reinstall changed an unrelated file or custom plugin.'
        }
    }
    $oldVersion = (Get-ItemProperty -LiteralPath $key).DisplayVersion
    # Unsupported preview ownership is not a valid claim on the directory.
    # Test the former version marker and a noncanonical suffix; restore the
    # current marker only after both attempts leave the fixture untouched.
    foreach ($unsupported in @("NotepadCP $oldVersion", ($owned + [char]10))) {
        [IO.File]::WriteAllText($marker, $unsupported, [Text.Encoding]::ASCII)
        $beforeOwnership = Get-NotepadCPInstallationState $root $key
        $refused = Start-Process -FilePath $Setup -ArgumentList '/S' -Wait -PassThru
        try {
            if ($refused.ExitCode -ne 1) { throw "Setup did not refuse noncanonical ownership (exit $($refused.ExitCode))." }
            if ((Get-NotepadCPInstallationState $root $key) -cne $beforeOwnership) {
                throw 'Setup changed files, Windows registration or shortcuts despite invalid ownership.'
            }
        } finally { $refused.Dispose() }
        Assert-NotepadCPUninstallRefused $un $root $key $Scratch
    }
    [IO.File]::WriteAllText($marker, $owned, [Text.Encoding]::ASCII)
    Test-NotepadCPShortcutChoice $Setup $binary $key 'unchecked'
    Test-NotepadCPShortcutChoice $Setup $binary $key 'closed' $true
    Test-NotepadCPShortcutChoice $Setup $binary $key 'unchecked' $true
    # A same-name unrelated shortcut must not be replaced or claimed.
    $shell = New-Object -ComObject WScript.Shell
    try {
        $foreign = $shell.CreateShortcut($desktopShortcut)
        try {
            $foreign.TargetPath = Join-Path $env:SystemRoot 'System32\notepad.exe'
            $foreign.Save()
        } finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($foreign) }
    } finally { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($shell) }
    $foreignHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $desktopShortcut).Hash
    Test-NotepadCPShortcutChoice $Setup $binary $key 'collision'
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $desktopShortcut).Hash -ne $foreignHash) {
        throw 'The foreign desktop shortcut was replaced.'
    }
    Remove-Item -LiteralPath $desktopShortcut
    Test-NotepadCPShortcutChoice $Setup $binary $key 'checked'
    Test-NotepadCPShortcutChoice $Setup $binary $key 'checked' $true
    Test-NotepadCPShortcutChoice $Setup $binary $key 'unchecked'
    # Emulate a byte-distinct previous image under the current ownership
    # marker. Appending non-executed overlay bytes leaves the PE runnable.
    [IO.File]::AppendAllText($binary, 'NotepadCP-rollback-smoke-overlay', [Text.Encoding]::ASCII)
    [IO.File]::AppendAllText($readme, 'NotepadCP-old-document-fixture', [Text.Encoding]::ASCII)
    $before = @{}
    foreach ($file in @($binary, $readme, $marker, $un, $sentinel, $customPlugin)) {
        $before[$file] = (Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash
    }
    foreach ($arguments in @('/S /WAITPID=-1',('/S /WAITPID=' + $PID))) {
        $failed = Start-Process -FilePath $Setup -ArgumentList $arguments -Wait -PassThru
        if ($failed.ExitCode -eq 0) { throw "Invalid or unrelated WAITPID was accepted: $arguments" }
    }
    $beforePaths = @(Get-ChildItem -LiteralPath $root -Force -Name | Sort-Object)
    foreach ($hold in @($binary, $readme)) {
        $locked = [IO.File]::Open($hold, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
        try {
            $failed = Start-Process -FilePath $Setup -ArgumentList '/S' -Wait -PassThru
            if ($failed.ExitCode -ne 1) { throw "Expected fully rolled-back failure for locked $hold; got $($failed.ExitCode)" }
        } finally { $locked.Dispose() }
        foreach ($file in $before.Keys) {
            if ((Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash -ne $before[$file]) {
                throw "Failed upgrade changed the old file: $file"
            }
        }
        $afterPaths = @(Get-ChildItem -LiteralPath $root -Force -Name | Sort-Object)
        if (@(Compare-Object $beforePaths $afterPaths).Count -ne 0) { throw 'A failed upgrade left a temporary file or removed an unrelated file.' }
        if ((Get-ItemProperty -LiteralPath $key).DisplayVersion -cne $oldVersion) { throw 'Failed upgrade changed Windows registration.' }
    }
    $waitProfile = Join-Path $Scratch 'waitpid-profile'
    # Start the byte-distinct older editor with no file. This is the setup
    # case previously failing to close, separate from the normal build smoke.
    $editor = Start-NotepadCPSmokeEditor $binary $waitProfile ''
    $oldWindow = [IntPtr]::Zero
    try {
        $oldWindow = Wait-NotepadCPWindow $editor
        # A direct installer launch has no WAITPID. Check that the probe
        # refuses explicitly without closing the editor or staging any files.
        $beforeManual = Get-NotepadCPInstallationState $root $key
        $manual = Start-Process -FilePath $Setup -ArgumentList '/S' -PassThru
        try {
            if (-not $manual.WaitForExit(12000)) { throw 'Silent direct setup did not return while the editor remained open.' }
            if ($manual.ExitCode -ne 1 -or $editor.HasExited -or
                (Get-NotepadCPInstallationState $root $key) -cne $beforeManual) {
                throw "Direct setup failed to safely refuse a running installed editor (exit $($manual.ExitCode))."
            }
        } finally { $manual.Dispose() }
        $updater = Start-Process -FilePath $Setup -ArgumentList "/S /WAITPID=$($editor.Id)" -PassThru
        try {
            # .onInit creates this named mutex before verifying the running
            # executable and waiting. Observe it without taking ownership.
            $ready = $false
            $clock = [Diagnostics.Stopwatch]::StartNew()
            do {
                if ($updater.HasExited) { throw "Installer exited before waiting (code $($updater.ExitCode))." }
                $transaction = $null
                if ([Threading.Mutex]::TryOpenExisting('Local\NotepadCP.InstallTransaction', [ref]$transaction)) {
                    $transaction.Dispose()
                    $ready = $true
                    break
                }
                Start-Sleep -Milliseconds 50
            } while ($clock.Elapsed.TotalSeconds -lt 5)
            if (-not $ready) { throw 'Installer never started its update transaction.' }
            $clock.Restart()
            do {
                if ($updater.WaitForExit(100)) { throw "Installer did not wait for the live editor (code $($updater.ExitCode))." }
                if ($editor.HasExited) { throw 'The old editor exited without receiving WM_CLOSE.' }
            } while ($clock.Elapsed.TotalMilliseconds -lt 1250)
            foreach ($file in $before.Keys) {
                if ((Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash -ne $before[$file]) {
                    throw "Installer wrote before the old editor exited: $file"
                }
            }
            $waitingPaths = @(Get-ChildItem -LiteralPath $root -Force -Name | Sort-Object)
            if (@(Compare-Object $beforePaths $waitingPaths).Count -ne 0) {
                throw 'Installer staged, added or removed files before the old editor exited.'
            }
            Send-NotepadCPClose $editor $oldWindow
            Wait-NotepadCPNormalExit $editor $waitProfile
            if (-not $updater.WaitForExit(25000)) { throw 'Upgrade timed out after the old editor exited.' }
            if ($updater.ExitCode -ne 0) { throw "Upgrade failed after the old editor exited (code $($updater.ExitCode))." }
        } finally {
            $null = $updater.WaitForExit(18000)
            $updater.Dispose()
        }
    } finally { Remove-NotepadCPSmokeProcess $editor $oldWindow }
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $binary).Hash -ne $expectedHash -or
        [IO.File]::ReadAllText($marker, [Text.Encoding]::ASCII) -cne $owned -or
        [IO.File]::ReadAllText($sentinel) -ne 'unrelated-file' -or
        [IO.File]::ReadAllText($customPlugin) -cne $customPluginText) {
        throw 'Upgrade did not publish the new application and preserve the unrelated fixtures.'
    }
    Test-NotepadCPGui $binary $Scratch
    [IO.File]::WriteAllText($marker, 'not-our-marker', [Text.Encoding]::ASCII)
    Assert-NotepadCPUninstallRefused $un $root $key $Scratch
    [IO.File]::WriteAllText($marker, $owned, [Text.Encoding]::ASCII)

    # Valid ownership uses the standard entry point, including NSIS's
    # temporary copy. Follow the end state, not just the launcher's status.
    $profilePath = Join-Path $waitProfile 'preferences.json'
    $profileHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $profilePath).Hash
    $proc = Start-Process -FilePath $un -ArgumentList '/S' -Wait -PassThru
    try {
        if ($proc.ExitCode -ne 0) { throw "Uninstaller launcher exited with code $($proc.ExitCode)." }
    } finally { $proc.Dispose() }
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    do {
        if (-not (Test-Path -LiteralPath $binary) -and -not (Test-Path -LiteralPath $marker) -and
            -not (Test-Path -LiteralPath $un) -and -not (Test-Path -LiteralPath $key) -and
            -not (Test-Path -LiteralPath $openWith)) { break }
        Start-Sleep -Milliseconds 150
    } while ([DateTime]::UtcNow -lt $deadline)
    if ((Test-Path -LiteralPath $binary) -or (Test-Path -LiteralPath $marker) -or
        (Test-Path -LiteralPath $un) -or (Test-Path -LiteralPath $key) -or
        (Test-Path -LiteralPath $openWith)) {
        throw 'Normal uninstall did not remove all owned app files and Windows registration.'
    }
    foreach ($shortcut in (Get-NotepadCPOwnedShortcuts)) {
        if (Test-Path -LiteralPath $shortcut) { throw "Normal uninstall did not remove the owned shortcut: $shortcut" }
    }
    if ([IO.File]::ReadAllText($sentinel) -ne 'unrelated-file' -or
        [IO.File]::ReadAllText($customPlugin) -cne $customPluginText -or
        (Get-FileHash -Algorithm SHA256 -LiteralPath $profilePath).Hash -ne $profileHash) {
        throw 'Normal uninstall changed or removed an unrelated file, custom plugin or editor profile.'
    }
    $expectedRemaining = @('plugins','plugins\preserve-for-test.json','preserve-for-test.txt') | Sort-Object
    $remaining = @(Get-ChildItem -LiteralPath $root -Force -Recurse | ForEach-Object {
        [IO.Path]::GetRelativePath($root, $_.FullName)
    } | Sort-Object)
    if (@(Compare-Object $expectedRemaining $remaining).Count -ne 0) {
        throw 'Normal uninstall left owned payload files or removed unrelated paths.'
    }
    Write-Host 'Windows installer smoke passed (install, same-version reinstall, completion shortcut choice/close/collision/upgrade, live editor direct setup refusal, invalid/unrelated wait PID rejection, locked executable, later-file rollback, wait-for-exit upgrade, launch, exact ownership refusal, uninstall and preservation).'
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
$packageFailure = $null
Push-Location -LiteralPath $repo
try {
    if ($SmokeInstaller) {
        if (!$MakeNsis) { throw 'Installer smoke requires Unicode NSIS.' }
        Test-NotepadCPPathGuard $MakeNsis $work
    }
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
    foreach ($doc in @('BUILD.md','USAGE.md','USAGE.zh-CN.md','plugins.md','plugin-porting.md','compatibility.md','preferences-matrix.md','windows-updates.md','licensing.md')) {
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
} catch { $packageFailure = $_; throw } finally {
    Pop-Location
    Invoke-NotepadCPSmokeCleanup $packageFailure {
        if (Test-Path -LiteralPath $work) { Remove-Item -LiteralPath $work -Recurse -Force }
    }
}
