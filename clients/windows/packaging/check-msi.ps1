<#
.SYNOPSIS
  Install the built Parachute MSI, check what a user sees, then remove it.

.DESCRIPTION
  For a throwaway Windows machine (the msi CI job), run as administrator. It
  installs the MSI silently and checks:
  - Apps and features lists Parachute (an uninstall entry named Parachute, with
    its version and the uninstall command);
  - the Start menu entry "Parachute" points at the app in the install folder
    and has its icon, and "Parachute (terminal)" points at freefall.cmd;
  - the installed app says its version and passes its self-test;
  - the installed files are there, and the installed brain imports, with the
    parts of pywin32 that mcp uses;
  - bin\ is on the machine PATH, and freefall-brain.cmd and freefall-windows.exe
    found by name there are the installed ones;
  - removing it while the app runs closes the app, without a restart, and takes
    away the entry, the Start menu entries, the folder and the PATH entry.
  Both msiexec logs are written next to the MSI.

.EXAMPLE
  pwsh clients/windows/packaging/check-msi.ps1 -Msi clients/windows/packaging/out/Parachute-0.3.0-x64.msi
#>
param(
  [Parameter(Mandatory = $true)] [string] $Msi,
  # Default: the version in the file name build-msi.ps1 gives it.
  [string] $Version = ""
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$Msi = (Resolve-Path -LiteralPath $Msi).Path
if (-not $Version) {
  if ((Split-Path -Leaf $Msi) -notmatch '^Parachute-(\d+\.\d+\.\d+)-x64\.msi$') { throw "pass -Version: no version in the file name $Msi" }
  $Version = $Matches[1]
}
$Logs = Split-Path -Parent $Msi
$InstallDir = Join-Path $env:ProgramFiles "Parachute"
$StartMenu = Join-Path $env:ProgramData "Microsoft\Windows\Start Menu\Programs"
# Start menu entry -> what it runs, in the install folder.
$Shortcuts = [ordered]@{
  "Parachute.lnk" = "bin\parachute-app.exe"
  "Parachute (terminal).lnk" = "freefall.cmd"
}
$UninstallKeys = @(
  "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*",
  "HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*"
)

function Get-AppsEntry {
  @(Get-ItemProperty -Path $UninstallKeys -ErrorAction SilentlyContinue |
    Where-Object { $_.PSObject.Properties["DisplayName"] -and $_.DisplayName -ceq "Parachute" })
}

function Invoke-Msiexec([string[]] $Arguments) {
  $p = Start-Process -FilePath "msiexec.exe" -ArgumentList $Arguments -Wait -PassThru
  # 3010: done, a restart is needed to finish; 1641: done, a restart was started.
  if ($p.ExitCode -notin @(0, 3010, 1641)) { throw "msiexec $($Arguments -join ' ') exited with $($p.ExitCode)" }
}

if (Get-AppsEntry) { throw "Parachute is already installed on this machine; this check needs a clean one" }

Write-Host "install"
Invoke-Msiexec @("/i", "`"$Msi`"", "/qn", "/norestart", "/l*v", "`"$(Join-Path $Logs 'install.log')`"")

$Entry = @(Get-AppsEntry)
if ($Entry.Count -ne 1) { throw "Apps and features: expected one Parachute entry, found $($Entry.Count)" }
$Entry = $Entry[0]
if ($Entry.DisplayVersion -ne $Version) { throw "Apps and features: version $($Entry.DisplayVersion), expected $Version" }
if ($Entry.Publisher -ne "Parachute") { throw "Apps and features: publisher '$($Entry.Publisher)'" }
if (-not ($Entry.UninstallString -match "MsiExec\.exe")) { throw "Apps and features: no uninstall command ($($Entry.UninstallString))" }
Write-Host "Apps and features: $($Entry.DisplayName) $($Entry.DisplayVersion)"

foreach ($f in @("freefall.cmd", "freefall-brain.cmd", "bin\freefall-brain.cmd", "bin\freefall-windows.exe", "bin\parachute-app.exe", "brain\python\python.exe", "LICENSE.txt")) {
  if (-not (Test-Path -LiteralPath (Join-Path $InstallDir $f))) { throw "missing after install: $f" }
}

# What a user types in a new CMD window finds both commands on PATH (public
# #1105: freefall-brain.cmd was only in the install folder, not on PATH). A new
# terminal reads PATH from the registry; this process still has the old one.
# The installer adds bin\ to the machine PATH (System="yes"), and the
# uninstall takes it away again (public #1131).
function Get-MachinePathEntries {
  @(([Environment]::GetEnvironmentVariable("Path", "Machine") + "") -split ";" |
    Where-Object { $_ } | ForEach-Object { $_.TrimEnd("\") })
}
$BinDir = Join-Path $InstallDir "bin"
if ((Get-MachinePathEntries) -notcontains $BinDir) { throw "machine PATH is missing $BinDir" }
# cmd.exe and where.exe look in the current folder before PATH: run from one
# with no launcher in it, so only the installed copy can answer (public #1131).
Push-Location -LiteralPath $env:TEMP
$OldPath = $env:Path
$env:Path = [Environment]::GetEnvironmentVariable("Path", "Machine") + ";" + [Environment]::GetEnvironmentVariable("Path", "User")
try {
  foreach ($Name in @("freefall-brain.cmd", "freefall-windows.exe")) {
    $Found = @(& where.exe $Name 2>$null)
    if ($LASTEXITCODE -ne 0 -or -not $Found) { throw "$Name is not on PATH after install" }
    $Want = Join-Path $BinDir $Name
    if ($Found[0].Trim() -ne $Want) { throw "$Name resolves to '$($Found[0])', expected '$Want'" }
    Write-Host "on PATH: $Name -> $($Found[0])"
  }
  # By name, through the bin\ launcher, to the brain: it answers --help.
  $Help = & cmd.exe /d /c "freefall-brain.cmd --help" | Out-String
  if ($LASTEXITCODE -ne 0 -or $Help -notmatch "usage") { throw "freefall-brain.cmd --help by name failed: $Help" }
  Write-Host "freefall-brain.cmd by name: starts the brain"
} finally {
  $env:Path = $OldPath
  Pop-Location
}
# The launchers keep CRLF line ends (cmd can miss a goto label in LF-only files).
$Launcher = [IO.File]::ReadAllText((Join-Path $InstallDir "freefall.cmd"))
if ($Launcher -match "[^\r]`n") { throw "freefall.cmd was installed with LF-only line ends" }

foreach ($Name in $Shortcuts.Keys) {
  $Shortcut = Join-Path $StartMenu $Name
  if (-not (Test-Path -LiteralPath $Shortcut)) { throw "no Start menu entry at $Shortcut" }
  $Link = (New-Object -ComObject WScript.Shell).CreateShortcut($Shortcut)
  $Want = Join-Path $InstallDir $Shortcuts[$Name]
  if ($Link.TargetPath -ne $Want) { throw "the Start menu entry $Name points at '$($Link.TargetPath)', expected '$Want'" }
  if ($Link.IconLocation -notmatch "parachute\.ico") { throw "the Start menu entry $Name has the icon '$($Link.IconLocation)'" }
  Write-Host "Start menu: $Name -> $($Link.TargetPath)"
}

$Python = Join-Path $InstallDir "brain\python\python.exe"
& $Python -I -B -c "import freefall.cli, pywintypes, win32api, win32con, win32job, mcp.os.win32.utilities; print('installed brain imports')"
if ($LASTEXITCODE -ne 0) { throw "the installed brain does not import" }

# The app is a program with a window: PowerShell waits for it only this way.
$AppExe = Join-Path $InstallDir "bin\parachute-app.exe"
foreach ($Argument in @("--version", "--self-test")) {
  $p = Start-Process -FilePath $AppExe -ArgumentList $Argument -Wait -PassThru
  if ($p.ExitCode -ne 0) { throw "the installed app: $Argument exited with $($p.ExitCode)" }
  Write-Host "the installed app: $Argument ok"
}

# An upgrade or a removal finds the app running, as it does on most PCs. Windows
# asks it to close and it does: no file is in use and no restart is needed.
$Running = Start-Process -FilePath $AppExe -ArgumentList "--tray" -PassThru
Start-Sleep -Seconds 5
if ($Running.HasExited) { throw "the installed app did not keep running (exit code $($Running.ExitCode))" }

Write-Host "uninstall, with the app running"
Invoke-Msiexec @("/x", "`"$Msi`"", "/qn", "/norestart", "/l*v", "`"$(Join-Path $Logs 'uninstall.log')`"")
if (-not $Running.WaitForExit(10000)) { throw "the app still runs after uninstall" }
Write-Host "the app closed when Windows asked it to (exit code $($Running.ExitCode))"
if (Get-AppsEntry) { throw "Apps and features still lists Parachute after uninstall" }
foreach ($Name in $Shortcuts.Keys) {
  if (Test-Path -LiteralPath (Join-Path $StartMenu $Name)) { throw "the Start menu entry $Name is still there after uninstall" }
}
if (Test-Path -LiteralPath $InstallDir) { throw "$InstallDir is still there after uninstall" }
if ((Get-MachinePathEntries) -contains $BinDir) { throw "machine PATH still has $BinDir after uninstall" }
Write-Host "install check: PASS"
