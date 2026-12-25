"""Exercise the MSI staging step without a toolchain or downloads."""

import os
import shutil
import subprocess
import sys
from pathlib import Path

import pytest
from test_check_msi import pe

REPO = Path(__file__).resolve().parents[1]
SCRIPT = Path("clients/windows/packaging/build-msi.ps1")
# build-msi.ps1 runs this on the client it built, so the fake checkout needs it.
CHECK_MSI = Path("scripts/ci/check_msi.py")


@pytest.mark.skipif(sys.platform != "win32" and not shutil.which("pwsh"), reason="needs PowerShell")
@pytest.mark.parametrize("checkout", ["plain", "build[2026]"])
def test_msi_uses_literal_checkout_paths(tmp_path, checkout):
    client, app = pe(["KERNEL32.dll"]), pe(["USER32.dll"])  # programs the import check passes
    stage = staged(tmp_path, checkout, client, app, "stopped before download")
    assert not (stage / "stale.txt").exists()
    assert (stage / "bin/freefall-windows.exe").read_bytes() == client
    assert (stage / "bin/parachute-app.exe").read_bytes() == app


@pytest.mark.skipif(sys.platform != "win32" and not shutil.which("pwsh"), reason="needs PowerShell")
def test_a_development_build_of_the_app_is_refused(tmp_path):
    app = pe(["USER32.dll"]) + b"...FREEFALL_DEV_PYTHON..."
    why = "parachute-app.exe is a development build: it reads FREEFALL_DEV_PYTHON"
    staged(tmp_path, "plain", pe(["KERNEL32.dll"]), app, why)


def staged(tmp_path: Path, checkout: str, client: bytes, app: bytes, ends_with: str) -> Path:
    """Run the build script over two made-up programs until it throws `ends_with`; its stage folder."""
    root = tmp_path / checkout
    script = root / SCRIPT
    script.parent.mkdir(parents=True)
    shutil.copyfile(REPO / SCRIPT, script)
    (root / CHECK_MSI).parent.mkdir(parents=True)
    shutil.copyfile(REPO / CHECK_MSI, root / CHECK_MSI)
    exe = root / "clients/target/release/freefall-windows.exe"
    exe.parent.mkdir(parents=True)
    exe.write_bytes(client)
    exe.with_name("parachute-app.exe").write_bytes(app)
    stage = script.parent / "out/stage"
    stage.mkdir(parents=True)
    (stage / "stale.txt").touch()

    command = r"""
    $ErrorActionPreference = 'Stop'
    function cargo {
        $global:LASTEXITCODE = 0
        $exe = Join-Path $env:CHECKOUT 'clients\target\release\freefall-windows.exe'
        @{ reason = 'compiler-artifact'; target = @{ name = 'freefall-windows' }; executable = $exe } |
            ConvertTo-Json -Compress
    }
    function Invoke-WebRequest { throw 'stopped before download' }
    try {
        $script = Join-Path $env:CHECKOUT 'clients\windows\packaging\build-msi.ps1'
        & $script -PythonUrl offline -PythonSha256 ('0' * 64)
    } catch {
        if ($_.Exception.Message -ne $env:ENDS_WITH) { throw }
        exit 0
    }
    exit 1
    """
    subprocess.run(
        [shutil.which("pwsh") or "powershell.exe", "-NoProfile", "-NonInteractive", "-Command", command],
        cwd=tmp_path,
        env={**os.environ, "CHECKOUT": str(root), "ENDS_WITH": ends_with},
        check=True,
        timeout=30,
    )
    return stage
