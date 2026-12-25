"""Public #2629: a look-alike repo copied the README and pointed to a Windows
download that was not Freefall. The README and the site's install section name
the only official download sources, say to check SHA256SUMS, and say where to
report a look-alike. Parachute's README has no download to offer yet: it says so
and links to no installer at all."""

import re
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
# Dev tree: the public README and site sources; the public tree serves them as
# README.md and docs/ with {{REPO_URL}} filled in.
PUBLIC = ROOT / "scripts" / "public"
README = PUBLIC / "README.md" if PUBLIC.is_dir() else ROOT / "README.md"
SITE = PUBLIC / "site" / "index.html" if PUBLIC.is_dir() else ROOT / "docs" / "index.html"
REPO_URL = r"(?:\{\{REPO_URL\}\}|https://github\.com/[\w.-]+/[\w.-]+)"


def test_the_readme_offers_no_download_and_names_the_only_official_place():
    text = README.read_text(encoding="utf-8")
    build = text[text.index("## Build it on Windows") :]
    note = build[: build.index("SHA256SUMS") + 400]
    assert "Security" in note and "no official downloads yet" in note
    repo = "https://github.com/villgass77888/parachute"
    assert f"{repo}/releases" in note and "only official downloads" in note
    assert re.search(r"look-alike .*" + re.escape(repo) + r"/issues", note, re.S)
    assert "install.sh" not in text and "/releases/latest/download/" not in text
    assert not re.search(r"\]\([^)]*\.(?:msi|exe|dmg|zip|AppImage)\)", text)
    assert set(re.findall(r"https://[^\s)]+/releases\b", text)) == {f"{repo}/releases"}


@pytest.mark.parametrize("page", [SITE], ids=["site"])
def test_the_install_section_names_the_official_downloads(page):
    text = page.read_text(encoding="utf-8")
    install = text[text.index("Install") :]
    note = install[: install.index("SHA256SUMS") + 400]
    assert "Security" in note and "only official downloads" in note
    assert re.search(REPO_URL + r"/releases", note) and "freefall.run" in note
    assert "SHA256SUMS" in note
    # The installer host the page itself prints ({{SITE_URL}}, the Pages site
    # after the export) is named as official, so the note never tells readers
    # to distrust the command under it.
    hosts = set(re.findall(r"curl -fsSL (\S+)/install\.sh", text))
    assert hosts, "the page prints no install.sh command"
    for host in hosts:
        assert host in note, f"the note does not name the installer host {host}"
    assert re.search(r"look-alike .*" + REPO_URL + r"/issues", note, re.S)
    # Near the top: before the first download link of the section.
    assert install.index("only official downloads") < install.index("/releases/latest/download/")
