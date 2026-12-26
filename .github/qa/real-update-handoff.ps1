param([Parameter(Mandatory=$true)][string]$FixedSetup,[Parameter(Mandatory=$true)][string]$FixedPortable)
$ErrorActionPreference='Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'Only disposable hosted runner' }
$root=Join-Path $env:LOCALAPPDATA 'Programs\NotepadCP'
$key='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\NotepadCP'
$openWith='HKCU:\Software\Classes\Applications\NotepadCP.exe'
if ((Test-Path $root) -or (Test-Path $key) -or (Test-Path $openWith)) { throw 'Pre-existing installation, do not touch' }
$work=Join-Path $env:RUNNER_TEMP 'real-public-upgrade'
$null=New-Item -ItemType Directory -Path $work
function Acquire-Official([string]$version,[string]$sha) {
    $asset="NotepadCP-$version-windows-x64-setup.exe"
    $path=Join-Path $work $asset
    $url="https://cpnotepad.github.io/updates/v$version/$asset"
    curl.exe --fail --silent --show-error --max-redirs 0 --output $path $url
    if ($LASTEXITCODE -ne 0 -or (Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant() -ne $sha) { throw "Official $version installer did not match actual verified Release" }
    return $path
}
$old=Acquire-Official '0.3.5' '8bb68cb207363f4ecdaf49461c942b9340ef3db3f0a09bdd6084d62e12b0b9c9'
$official=Acquire-Official '0.3.6' 'fa31623bc89d83038232811bc143b02f1321f38f2824513b2eb82151efb134a1'
$exe=Join-Path $root 'NotepadCP.exe'
$oldHash='eaef0091646cca138cd087ba6e2b9d90fb21f40601a63cab9380778ec7788355'
$fixedDir=Join-Path $work 'candidate'
Expand-Archive $FixedPortable $fixedDir
$fixedHash=(Get-FileHash (Join-Path $fixedDir 'NotepadCP.exe')).Hash.ToLowerInvariant()
function Install-Old {
    $p=Start-Process -FilePath $old -ArgumentList '/S' -PassThru -Wait
    if ($p.ExitCode -ne 0 -or (Get-FileHash -LiteralPath $exe).Hash.ToLowerInvariant() -ne $oldHash) { throw 'Actual 0.3.5 install failed' }
}
function Wait-Visible($p) {
    $deadline=(Get-Date).AddSeconds(20)
    do {
        Start-Sleep -Milliseconds 100
        $p.Refresh()
        if ($p.HasExited) { throw "editor exited $($p.ExitCode)" }
        if ($p.MainWindowHandle -ne 0) { return }
    } while ((Get-Date) -lt $deadline)
    throw 'Original editor no native window'
}
function Wait-Setup([string]$setup,[string]$arg) {
    $p=Start-Process -FilePath $setup -ArgumentList $arg -PassThru
    if (!$p.WaitForExit(90000)) { throw 'setup timed out' }
    return $p.ExitCode
}
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class WaitDiagnostic {
  [DllImport("kernel32.dll", SetLastError=true)]
  public static extern IntPtr OpenProcess(uint access, bool inherit, uint id);
  [DllImport("kernel32.dll", SetLastError=true, CharSet=CharSet.Unicode, ExactSpelling=true)]
  public static extern bool QueryFullProcessImageNameW(IntPtr p, uint flags, StringBuilder b, ref uint n);
  [DllImport("kernel32.dll", SetLastError=true)]
  public static extern uint WaitForSingleObject(IntPtr p, uint milliseconds);
  [DllImport("kernel32.dll", SetLastError=true)]
  public static extern bool CloseHandle(IntPtr p);
}
'@
function Stop-ThenWait([string]$setup,[string]$name,[bool]$mustPass) {
    $env:NOTEPADCP_CONFIG_DIR=Join-Path $work ("profile-"+$name)
    $null=New-Item -ItemType Directory -Path $env:NOTEPADCP_CONFIG_DIR -Force
    $file=Join-Path $env:NOTEPADCP_CONFIG_DIR 'not-part-of-setup.txt'
    [IO.File]::WriteAllText($file,"must survive $name")
    $doc=Join-Path $work ("user-document-"+$name+".txt")
    [IO.File]::WriteAllText($doc,'saved before normal close')
    $p=Start-Process -FilePath $exe -ArgumentList ('"'+$doc+'"') -PassThru
    $hold=[WaitDiagnostic]::OpenProcess(0x101000,$false,[uint32]$p.Id)
    if ($hold -eq [IntPtr]::Zero) { throw 'Could not hold exact process' }
    try {
        Wait-Visible $p
        # Check the setup's actual access mask and exact image while alive.
        [uint32]$cap=1024; $text=[Text.StringBuilder]::new(1024)
        if (![WaitDiagnostic]::QueryFullProcessImageNameW($hold,0,$text,[ref]$cap) -or $text.ToString() -ine $exe) { throw 'Expected exact installed live editor image' }
        if (![bool]$p.CloseMainWindow()) { throw 'Could not request normal editor close' }
        if (!$p.WaitForExit(25000) -or $p.ExitCode -ne 0 -or [WaitDiagnostic]::WaitForSingleObject($hold,0) -ne 0) { throw 'Normal editor exit not confirmed' }
        # A retained process handle deliberately keeps the already terminated object
        # alive; cover the real post-exit window between the two installer APIs.
        $again=[WaitDiagnostic]::OpenProcess(0x101000,$false,[uint32]$p.Id)
        if ($again -eq [IntPtr]::Zero) { throw 'Exited kernel object unexpectedly not accessible while held' }
        try {
            [uint32]$cap=1024; $text=[Text.StringBuilder]::new(1024)
            $canQuery=[WaitDiagnostic]::QueryFullProcessImageNameW($again,0,$text,[ref]$cap)
            $err=[Runtime.InteropServices.Marshal]::GetLastWin32Error()
            Write-Host "Exact old editor process exited, retained handle. QueryFullProcessImageName success=$canQuery, error=$err, wait=$([WaitDiagnostic]::WaitForSingleObject($again,0))"
        } finally {$null=[WaitDiagnostic]::CloseHandle($again)}
        if ($mustPass) {
            # The now-signaled original object is no authority to replace an
            # installation opened by a different editor instance meanwhile.
            $env:NOTEPADCP_CONFIG_DIR=Join-Path $work "second-live-profile"
            $second=Start-Process -FilePath $exe -PassThru
            try {
                Wait-Visible $second
                $busy=Wait-Setup $setup "/S /WAITPID=$($p.Id)"
                if ($busy -eq 0 -or $second.HasExited -or (Get-FileHash $exe).Hash.ToLowerInvariant() -ne $oldHash) { throw 'Did not reject second live editor after initial exit' }
                Write-Host 'Fixed candidate rejects exact installation still in use after the earlier PID exited.'
                if (!$second.CloseMainWindow() -or !$second.WaitForExit(25000) -or $second.ExitCode -ne 0) { throw 'Second editor did not exit normally' }
            } finally { $second.Dispose() }
        }
        $code=Wait-Setup $setup "/S /WAITPID=$($p.Id)"
        $after=(Get-FileHash -LiteralPath $exe).Hash.ToLowerInvariant()
        Write-Host "$name original installed 0.3.5 -> candidate installer: exit $code, installed binary $after"
        if ($mustPass -and ($code -ne 0 -or $after -ne $fixedHash)) { throw 'Fixed installer must complete safe post-exit handoff' }
        if (!$mustPass -and $code -ne 0 -and $after -ne $oldHash) { throw 'Old failure mutated installed program' }
        if ([IO.File]::ReadAllText($file) -cne "must survive $name" -or [IO.File]::ReadAllText($doc) -cne 'saved before normal close') { throw 'Setup mutated original document or profile' }
        return $code
    } finally { $null=[WaitDiagnostic]::CloseHandle($hold); $p.Dispose() }
}
function Uninstall-QA {
    $un=Join-Path $root 'Uninstall.exe'
    $p=Start-Process -FilePath $un -ArgumentList '/S' -PassThru -Wait
    $deadline=(Get-Date).AddSeconds(15)
    while (((Test-Path $exe) -or (Test-Path $key)) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 100 }
    if ((Test-Path $exe) -or (Test-Path $key)) { throw 'Fixture uninstall did not leave a clean target' }
    if (Test-Path $root) {
        if (@(Get-ChildItem -LiteralPath $root -Force).Count -ne 0) { throw 'Fixture uninstall left unexpected directory contents' }
        [IO.Directory]::Delete($root,$false)
    }
}
Install-Old
$oldResult=Stop-ThenWait $official 'published-0.3.6' $false
Uninstall-QA
Install-Old
$before=(Get-FileHash $exe).Hash
# Active but unrelated PowerShell PID must be rejected; must not close or replace.
$bad=Wait-Setup $FixedSetup "/S /WAITPID=$PID"
if ($bad -eq 0 -or (Get-FileHash $exe).Hash -ne $before) { throw 'Fixed installer accepted unrelated live PID' }
$result=Stop-ThenWait $FixedSetup 'fixed-candidate' $true
Uninstall-QA
Write-Host "PAST OFFICIAL RESULT=$oldResult; FIXED RESULT=$result. Real official 0.3.5 MSI-free per-user install, normal quit, waited exited process, unrelated-PID rejection, installed bytes and preserved user files verified."
