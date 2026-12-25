# SPDX-License-Identifier: MIT
# Portable pre-tag check; the native CI job still performs the real GUI/NSIS smoke tests.
$ErrorActionPreference = 'Stop'
function Read-PackageScript([string]$Name) {
    $tokens = $null
    $parseErrors = $null
    $path = Join-Path $PSScriptRoot $Name
    $ast = [System.Management.Automation.Language.Parser]::ParseFile($path, [ref]$tokens, [ref]$parseErrors)
    if ($parseErrors.Count -ne 0) { throw ($parseErrors | Out-String) }
    return $ast
}
$scriptAst = Read-PackageScript 'windows.ps1'
$null = Read-PackageScript 'windows-pe.ps1'
$wait = $scriptAst.Find({param($n)
    $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq 'Wait-NotepadCPWindow'
}, $true)
if ($null -eq $wait) { throw 'Wait function not found in packaging script.' }
# Only relax the native process parameter type in the isolated harness;
# the real condition, refresh loop, and error paths are copied verbatim.
. ([scriptblock]::Create($wait.Extent.Text.Replace('[Diagnostics.Process]$Process','$Process')))
function Start-Sleep { param([int]$Milliseconds) }
function Test-NotepadCPWindowOwner([IntPtr]$Window, [uint32]$ProcessId) {
    return $Window -eq [IntPtr]7101 -and $ProcessId -eq 42
}
function New-EditorDouble([object[]]$Frames) {
    $fake = [pscustomobject]@{
        Id = 42
        MainWindowHandle = [IntPtr]::Zero
        MainWindowTitle = ''
        HasExited = $false
        ExitCode = 13
        Frames = $Frames
        Cursor = -1
    }
    $fake | Add-Member ScriptMethod Refresh {
        $this.Cursor++
        if ($this.Cursor -ge $this.Frames.Count) { $this.HasExited = $true; return }
        $this.MainWindowTitle = $this.Frames[$this.Cursor][0]
        $this.MainWindowHandle = [IntPtr]$this.Frames[$this.Cursor][1]
    }
    return $fake
}
$expected = 'C:\Notepad testing\中文 smoke file.txt - NotepadCP'
$badPath = 'D:\Other directory\中文 smoke file.txt - NotepadCP'
$fileOnly = '中文 smoke file.txt - NotepadCP'
$blank = '新文件 1 - NotepadCP'
$start = @( @('NotepadCP',7101), @($blank,7101), @($badPath,7101), @($fileOnly,7101), @($expected,7102), @($expected,7101) )
$editor = New-EditorDouble $start
$handle = Wait-NotepadCPWindow $editor $expected
if ($handle -ne [IntPtr]7101 -or $editor.Cursor -ne 5) { throw 'Accepted a boot, mistaken path, filename only, or another process window.' }
$editor = New-EditorDouble @( @('NotepadCP',7101), @($blank,7101) )
$handle = Wait-NotepadCPWindow $editor
if ($handle -ne [IntPtr]7101 -or $editor.Cursor -ne 1) { throw 'Without an expected title, the owned initialized editor window should still be accepted.' }
$editor = New-EditorDouble @( @($fileOnly,7101), @($badPath,7101) )
try {
    $null = Wait-NotepadCPWindow $editor $expected
    throw 'Accepted filename-only or another directory.'
} catch {
    if ($_.Exception.Message -notlike '*before opening a window (exit code 13)*') { throw }
}
Write-Host 'Both Windows packaging scripts parse; exact Unicode path, skipped provisional/incorrect titles and wrong HWND, ordinary blank-window smoke, and exit failure passed.'

# Exercise the production NSIS link selector and the cleanup/error paths without
# starting a real installer. The tag workflow still performs all native clicks.
function Import-SmokeFunction([string]$Name) {
    $fn = $scriptAst.Find({param($node) $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq $Name}, $true)
    if (!$fn) { throw "Missing production helper $Name" }
    return [scriptblock]::Create($fn.Extent.Text.Replace('[Diagnostics.Process]$Process','$Process'))
}
. (Import-SmokeFunction 'Wait-NotepadCPSetupLink')
. (Import-SmokeFunction 'Close-NotepadCPSmokeSetup')
. (Import-SmokeFunction 'Invoke-NotepadCPSmokeCleanup')

$script:seen = @()
function Wait-NotepadCPSetupControl($Process,[string]$ClassName,[string[]]$Labels) {
    if ($Process.Id -ne 99 -or $ClassName -cne 'Button') { throw "Wrong NSIS runtime owner/class: $ClassName" }
    $script:seen = @($Labels)
    return [IntPtr]4011
}
foreach ($expectedLabels in @(@('Options  +','自定义选项  +'), @('Options  −','收起选项  −'), @('Close setup','关闭安装器'))) {
    $handle = Wait-NotepadCPSetupLink ([pscustomobject]@{Id=99}) $expectedLabels
    if ($handle -ne [IntPtr]4011 -or ($script:seen -join '|') -cne ($expectedLabels -join '|')) { throw 'Exact setup link labels were changed.' }
}
$links = @($scriptAst.FindAll({param($n) $n -is [System.Management.Automation.Language.CommandAst] -and $n.GetCommandName() -eq 'Wait-NotepadCPSetupLink'}, $true))
if ($links.Count -ne 3) { throw 'All three real NSIS link controls must use the native selector.' }

function New-SetupDouble([bool]$Exited, [bool]$Graceful) {
    $p = [pscustomobject]@{Id=99; HasExited=$Exited; Graceful=$Graceful; Closed=0; Killed=0; Waits=0; Disposed=0}
    $p | Add-Member ScriptMethod CloseMainWindow { $this.Closed++; return $true }
    $p | Add-Member ScriptMethod WaitForExit { param($ms) $this.Waits++; $this.HasExited = $this.Graceful -or $this.Killed -eq 1; return $this.HasExited }
    $p | Add-Member ScriptMethod Kill { $this.Killed++ }
    $p | Add-Member ScriptMethod Dispose { $this.Disposed++ }
    return $p
}
foreach ($case in @(@($true,$false,0,0,0),@($false,$true,1,0,1),@($false,$false,1,1,2))) {
    $p = New-SetupDouble $case[0] $case[1]
    Close-NotepadCPSmokeSetup $p
    if ($p.Closed -ne $case[2] -or $p.Killed -ne $case[3] -or $p.Waits -ne $case[4] -or $p.Disposed -ne 1) { throw 'Setup process cleanup did not respect its lifecycle.' }
}
$originalSeen = $false
try {
    $primary = $null
    try { throw 'first GUI failure' } catch { $primary=$_; throw } finally { Invoke-NotepadCPSmokeCleanup $primary {throw 'secondary locked file'} -WarningAction SilentlyContinue }
} catch { if ($_.Exception.Message -cne 'first GUI failure') { throw }; $originalSeen = $true }
if (!$originalSeen) { throw 'The primary smoke error was suppressed.' }
$failed = $false
try { Invoke-NotepadCPSmokeCleanup $null {throw 'cleanup only failure'} } catch { $failed = $_.Exception.Message -ceq 'cleanup only failure' }
if (!$failed) { throw 'Cleanup-only failure was masked.' }
Write-Host 'Runtime BUTTON link selectors, three exact-label lookups, scoped process shutdown and primary error preservation passed.'
