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
