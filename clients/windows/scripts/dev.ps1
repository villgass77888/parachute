<#
.SYNOPSIS
  One command for each check on Windows, without make (the Makefile is POSIX).

.DESCRIPTION
  venv        create .venv (Python 3.12, needs uv) with the brain and its test tools
  test        every Rust client test, with the real brain (make test-clients)
  protocol    the protocol tests that run on Windows (make test-protocol)
  lint        cargo fmt check, clippy, leak and conflict scans
  lint-linux  clippy for x86_64 Linux: checks shared code, runs nothing
  python      the brain's own suite, in -Shards parallel parts
  e2e         real-desktop tests: they take over the desktop, see below
  timing      real-desktop timings, release build

  e2e and timing need -OnThisDesktop. They say first what they will open,
  press and capture. Each test runs in its own process. Pick another test file
  with -Package and -Test, and one test with -Only.

  Writes only under .scratch\ and the build folders. Respects CARGO_TARGET_DIR;
  set it to a short path (C:\ft) if the linker fails with LNK1104. Works in
  Windows PowerShell 5.1 and PowerShell 7. Exit code: 0 when everything passed,
  1 when something failed or was skipped, 2 for wrong use.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File clients\windows\scripts\dev.ps1 lint
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File clients\windows\scripts\dev.ps1 timing -OnThisDesktop
#>
param(
  [Parameter(Position = 0)]
  [ValidateSet("help", "venv", "test", "protocol", "lint", "lint-linux", "python", "e2e", "timing")]
  [string] $Command = "help",
  [string] $Package = "freefall-windows",
  [string] $Test = "",
  [string] $Only = "",
  [ValidateRange(1, 16)] [int] $Shards = 5,
  [switch] $OnThisDesktop
)

# Never "Stop": cargo, pip and uv write progress to stderr, and Windows
# PowerShell 5.1 would turn that into a terminating error once redirected.
# Every native command's exit code is checked instead.
$ErrorActionPreference = "Continue"
$Root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot "..\..\..")).Path
$Python = Join-Path $Root ".venv\Scripts\python.exe"
$Manifest = Join-Path $Root "clients\Cargo.toml"
$Scratch = Join-Path $Root ".scratch\dev"
$script:Failed = @()

function Invoke-Step([string] $Name, [scriptblock] $Body) {
  Write-Host "== $Name"
  $watch = [Diagnostics.Stopwatch]::StartNew()
  $global:LASTEXITCODE = 0
  & $Body | Out-Host
  $code = $LASTEXITCODE
  $word = if ($code -eq 0) { "ok" } else { "FAILED (exit $code)" }
  Write-Host ("== {0}: {1}, {2:n1} s" -f $Name, $word, $watch.Elapsed.TotalSeconds)
  if ($code -ne 0) { $script:Failed += $Name }
}

function Stop-WrongUse([string] $Why) {
  Write-Host "dev.ps1: $Why"
  exit 2
}

function Assert-Python {
  if (-not (Test-Path -LiteralPath $Python)) { Stop-WrongUse "no .venv yet: run dev.ps1 venv first" }
  $env:FREEFALL_PYTHON = $Python
}

# The toolchain the Makefile pins, never the default one.
function Initialize-Rust {
  if (-not (Get-Command rustup -ErrorAction SilentlyContinue)) {
    $env:PATH = (Join-Path $env:USERPROFILE ".cargo\bin") + ";" + $env:PATH
  }
  if (-not (Get-Command rustup -ErrorAction SilentlyContinue)) { Stop-WrongUse "rustup is not installed" }
  $pin = Select-String -LiteralPath (Join-Path $Root "Makefile") -Pattern '^RUST_TOOLCHAIN := (\S+)'
  if (-not $pin) { Stop-WrongUse "the Makefile names no RUST_TOOLCHAIN" }
  $script:Toolchain = $pin.Matches[0].Groups[1].Value
}

# Write "--" in quotes when calling this: PowerShell drops a bare -- itself.
function Invoke-Cargo { rustup run $script:Toolchain cargo @args }

# Start a Python script now and read it with Wait-Script: for slow checks that
# need no cargo and can run next to one.
function Start-Script([string] $Name, [string] $Arguments) {
  New-Item -ItemType Directory -Force -Path $Scratch | Out-Null
  $log = Join-Path $Scratch "$Name.log"
  $p = Start-Process -FilePath $Python -ArgumentList $Arguments -WorkingDirectory $Root -NoNewWindow -PassThru -RedirectStandardOutput $log -RedirectStandardError "$log.err"
  $null = $p.Handle  # without this, 5.1 forgets the exit code
  [pscustomobject] @{ Process = $p; Log = $log }
}

function Wait-Script($Run) {
  $Run.Process.WaitForExit()
  Get-Content -LiteralPath $Run.Log, "$($Run.Log).err"
  $global:LASTEXITCODE = $Run.Process.ExitCode
}

# --- the brain's suite, split into parts that run at the same time ----------

function Invoke-PythonSuite {
  Assert-Python
  # tests/test_install_script.py runs sh. Git has one; add it for this run only.
  if (-not (Get-Command sh -ErrorAction SilentlyContinue)) {
    $git = Get-Command git -ErrorAction SilentlyContinue
    if ($git) {
      $sh = Join-Path (Split-Path (Split-Path $git.Source)) "usr\bin"
      if (Test-Path -LiteralPath (Join-Path $sh "sh.exe")) { $env:PATH = "$env:PATH;$sh" }
    }
  }
  $env:PYTHONDONTWRITEBYTECODE = "1"
  $out = Join-Path $Scratch "python"
  New-Item -ItemType Directory -Force -Path $out | Out-Null
  # Large files first, dealt out like cards, so the parts take about as long.
  $files = @(Get-ChildItem -LiteralPath (Join-Path $Root "tests") -Filter "test_*.py" | Sort-Object Length -Descending)
  $runs = @()
  for ($k = 0; $k -lt $Shards; $k++) {
    $mine = @(for ($i = $k; $i -lt $files.Count; $i += $Shards) { "tests/" + $files[$i].Name })
    if (-not $mine) { continue }
    # Each part has its own temp folder: pytest cleans the shared one.
    $list = Join-Path $out "files$k.txt"
    [IO.File]::WriteAllLines($list, [string[]] $mine)
    $log = Join-Path $out "part$k.log"
    $start = @{
      FilePath               = $Python
      ArgumentList           = "-m pytest -p no:cacheprovider --basetemp `"$out\tmp$k`" `"@$list`""
      WorkingDirectory       = $Root
      RedirectStandardOutput = $log
      RedirectStandardError  = "$log.err"
      NoNewWindow            = $true
      PassThru               = $true
    }
    $p = Start-Process @start
    $null = $p.Handle  # without this, 5.1 forgets the exit code
    $runs += [pscustomobject] @{ Process = $p; Log = $log }
  }
  $bad = 0
  foreach ($r in $runs) {
    $r.Process.WaitForExit()
    if ($r.Process.ExitCode -ne 0) { $bad++ }
    Get-Content -LiteralPath $r.Log | Where-Object { $_ -match '^(FAILED|ERROR) ' }
    Get-Content -LiteralPath $r.Log -Tail 1
    if ($r.Process.ExitCode -notin 0, 1) { Get-Content -LiteralPath "$($r.Log).err" -Tail 5 }
  }
  "logs: $out"
  $global:LASTEXITCODE = if ($bad) { 1 } else { 0 }
}

# --- real-desktop tests ------------------------------------------------------

function Initialize-Foreground {
  if ("DevForeground" -as [type]) { return }
  Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class DevForeground {
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
}
"@
}

function Get-ForegroundPid {
  $id = [uint32] 0
  [void] [DevForeground]::GetWindowThreadProcessId([DevForeground]::GetForegroundWindow(), [ref] $id)
  $id
}

# A window of our own in front, so keys a test sends land there and never in
# the user's app. It is the fixture under another file name: tests look their
# target up by file name and must not find this one. Null: it did not come to
# the front.
function Start-NeutralWindow([string] $Fixture) {
  $copy = Join-Path $Scratch "neutral-window.exe"
  Copy-Item -LiteralPath $Fixture -Destination $copy -Force
  $p = Start-Process -FilePath $copy -ArgumentList "--at 700,420" -PassThru -NoNewWindow -RedirectStandardOutput (Join-Path $Scratch "neutral.log")
  for ($i = 0; $i -lt 30; $i++) {
    Start-Sleep -Milliseconds 100
    if ((Get-ForegroundPid) -eq $p.Id) { return $p }
    $p.Refresh()
    if ($p.HasExited) { return $null }
    if ($p.MainWindowHandle -ne [IntPtr]::Zero) { [void] [DevForeground]::SetForegroundWindow($p.MainWindowHandle) }
  }
  Stop-Neutral $p
  return $null
}

function Stop-Neutral($Process) {
  if ($Process -and -not $Process.HasExited) { $Process.Kill(); [void] $Process.WaitForExit(5000) }
}

function Invoke-DesktopTests([string] $Name, [string[]] $Build, [bool] $SendsKeys, [string[]] $Says) {
  Write-Host "This uses your real desktop:"
  $Says | ForEach-Object { Write-Host "  - $_" }
  Write-Host "  - keep your hands off the mouse and keyboard until it says it is done"
  if (-not $OnThisDesktop) { Stop-WrongUse "nothing was run. Add -OnThisDesktop to run it here" }
  Assert-Python
  Initialize-Rust
  New-Item -ItemType Directory -Force -Path $Scratch | Out-Null
  $cargo = @("test", "--locked", "--manifest-path", $Manifest, "-p", $Package, "--test", $Name) + $Build
  # Build and list first, so the desktop is only needed for the tests themselves.
  $tests = @(Invoke-Cargo @cargo "--" --list --format terse | Where-Object { $_ -match ': test$' } | ForEach-Object { $_ -replace ': test$', '' })
  if ($Only) { $tests = @($tests | Where-Object { $_ -eq $Only }) }
  if (-not $tests) {
    Write-Host "no test to run in $Name"
    $script:Failed += $Name
    return
  }
  $fixture = $null
  # Tests of another package find it next to themselves.
  Invoke-Cargo build --locked --manifest-path $Manifest -p freefall-windows --bin freefall-fixture
  if ($SendsKeys) {
    Initialize-Foreground
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root "clients\target" }
    $fixture = Join-Path $target "debug\freefall-fixture.exe"
  }
  $before = $env:FREEFALL_WINDOWS_E2E
  $env:FREEFALL_WINDOWS_E2E = "1"
  try {
    foreach ($t in $tests) {
      $neutral = $null
      if ($SendsKeys) {
        $neutral = Start-NeutralWindow $fixture
        if (-not $neutral) {
          Write-Host "== ${t}: SKIPPED, no neutral window could be put in front, so no key was sent"
          $script:Failed += "$t (skipped)"
          continue
        }
      }
      try {
        Invoke-Step $t { Invoke-Cargo @cargo "--" --exact $t --test-threads=1 --nocapture }
      } finally {
        Stop-Neutral $neutral
      }
    }
  } finally {
    $env:FREEFALL_WINDOWS_E2E = $before
  }
  Write-Host "Done: the desktop is yours again."
}

# --- commands ------------------------------------------------------------------

Push-Location -LiteralPath $Root
try {
  switch ($Command) {
    "help" { Get-Help $PSCommandPath | Out-Host }
    "venv" {
      if (-not (Get-Command uv -ErrorAction SilentlyContinue)) { Stop-WrongUse "uv is not installed (winget install astral-sh.uv)" }
      if (-not (Test-Path -LiteralPath $Python)) { Invoke-Step "create .venv" { uv venv --quiet --python 3.12 .venv } }
      Invoke-Step "install the brain" { uv pip install --quiet --python $Python -e ".[dev]" }
    }
    "test" {
      Assert-Python
      Initialize-Rust
      Invoke-Step "client tests" { Invoke-Cargo test --locked --manifest-path $Manifest }
    }
    "protocol" {
      Assert-Python
      Initialize-Rust
      Invoke-Step "brain against the schema" { & $Python -m pytest -p no:cacheprovider tests/test_protocol_spec.py }
      Invoke-Step "client core against the schema" { Invoke-Cargo test --locked --manifest-path $Manifest -p freefall-client-core --test spec }
      Invoke-Step "protocol crate against the schema" { Invoke-Cargo test --locked --manifest-path $Manifest -p freefall-protocol --test spec }
    }
    "lint" {
      Assert-Python
      Initialize-Rust
      $leaks = Start-Script "leaks" "scripts/ci/gate.py leaks"
      Invoke-Step "cargo fmt" { Invoke-Cargo fmt --manifest-path $Manifest --all --check }
      Invoke-Step "clippy" { Invoke-Cargo clippy --locked --manifest-path $Manifest --workspace --all-targets "--" -D warnings }
      Invoke-Step "conflict markers" { & $Python scripts/ci/gate.py conflicts }
      Invoke-Step "leak scan" { Wait-Script $leaks }
      $new = @(git ls-files --others --exclude-standard)
      if ($new) { Write-Host "note: the scans read tracked files only; git add these to have them checked: $($new -join ', ')" }
    }
    "lint-linux" {
      Initialize-Rust
      $linux = "x86_64-unknown-linux-gnu"
      if (@(rustup target list --installed --toolchain $script:Toolchain) -notcontains $linux) {
        Stop-WrongUse "missing: rustup target add $linux --toolchain $($script:Toolchain)"
      }
      $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root "clients\target" }
      Invoke-Step "clippy for Linux" {
        Invoke-Cargo clippy --locked --manifest-path $Manifest --workspace --all-targets --target $linux --target-dir (Join-Path $target "linux-check") "--" -D warnings
      }
    }
    "python" { Invoke-Step "brain tests" { Invoke-PythonSuite } }
    "e2e" {
      $name = if ($Test) { $Test } else { "e2e_windows" }
      Invoke-DesktopTests $name @() $true @(
        "opens a small test window and a neutral one, and closes them again",
        "presses keys (Esc four times, Shift once) into the neutral window",
        "captures the main display in memory: nothing is saved or sent"
      )
    }
    "timing" {
      $name = if ($Test) { $Test } else { "timing_windows" }
      Invoke-DesktopTests $name @("--release") $false @(
        "opens a small test window on the main display, three times",
        "captures the main display in memory: nothing is saved or sent",
        "presses no key and does not move the mouse"
      )
    }
  }
} finally {
  Pop-Location
}
if ($script:Failed) {
  Write-Host "dev.ps1 ${Command}: FAILED: $($script:Failed -join ', ')"
  exit 1
}
