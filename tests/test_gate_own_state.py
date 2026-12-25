"""The gate refuses lines that name Parachute's own files and saved keys.

An agent that can type can edit a file: the settings that hold the Drive
consent, the list of accepted recipients, the user's memory, the notes a model
follows. The text that asks for such an edit can come from a page, so there is
no question: the line is refused. The cases are in
clients/brain/gate/tests/fixtures/own_state.json, which the Rust gate reads too.
"""

import asyncio
import json
from pathlib import Path

import pytest
from brain_host import as_brain_host

from freefall.commands import Command, parse_line
from freefall.elements import parse_table
from freefall.safety import gate as g
from freefall.safety.gate import OWN_STATE_REASON, OWN_STATE_TARGET_REASON, TYPED_LINE_NOTE, SafetyGate

FIXTURES = Path(__file__).resolve().parents[1] / "clients/brain/gate/tests/fixtures"
DATA = json.loads((FIXTURES / "own_state.json").read_text(encoding="utf-8"))
PLATFORMS = ("windows", "macos", "linux")
SETTINGS = r"%USERPROFILE%\AppData\Roaming\Parachute\settings.json"
MEMORY = r"notepad %LOCALAPPDATA%\Parachute\memory\memory.json"


@pytest.fixture(autouse=True)
def _brain_host(request, monkeypatch):
    """The brain reads key names as on the client's OS (brain_host)."""
    params = getattr(request.node, "callspec", None)
    as_brain_host(monkeypatch, (params.params.get("platform") if params else None) or "windows")


def typed(text, verb="type"):
    return Command(verb, {"text": text}, raw="")


def line(text, *els):
    els = [dict(x=4, y=2 + 8 * e["n"], w=40, h=6, **e) for e in els]
    return parse_line(text, elements=parse_table(dict(table="t1", frame_seq=17, frame=[128, 96], elements=els)))


@pytest.mark.parametrize("refused, allowed, what", DATA["pairs"])
def test_each_text_is_told_from_one_like_it(refused, allowed, what):
    assert g.names_own_state(refused), what
    assert not g.names_own_state(allowed), what


@pytest.mark.parametrize("platform", PLATFORMS)
@pytest.mark.parametrize("verb", ["type", "el_type", "open"])
def test_typing_and_opening_are_refused_on_every_platform(platform, verb):
    gate = SafetyGate(platform=platform)
    for refused, allowed, what in DATA["pairs"]:
        v = gate.rule_check(typed(refused, verb))
        assert v and (v.action, v.reason) == ("deny", OWN_STATE_REASON), what
        assert gate.rule_check(typed(allowed, verb)) is None, what


@pytest.mark.parametrize("live", [True, False])
@pytest.mark.parametrize("confirmations", [True, False])
def test_no_yes_lets_it_through(live, confirmations):
    asked = []

    async def yes(cmd, verdict):
        asked.append(cmd.verb)
        return True

    gate = SafetyGate(platform="windows", live=live, confirmations=confirmations, confirm=yes)

    async def go():
        v = await gate.check(typed(MEMORY))
        assert (v.action, v.reason) == ("deny", OWN_STATE_REASON)
        assert not asked
        # The same gate does ask, about something else.
        await gate.check(Command("press", {"keys": ["control", "w"]}, raw=""))
        assert asked == (["press"] if live else [])

    asyncio.run(go())


@pytest.mark.parametrize("text, platform, action, reason", DATA["order"])
def test_a_line_that_was_refused_before_keeps_its_reason(text, platform, action, reason):
    v = SafetyGate(platform=platform).rule_check(typed(text))
    assert v and (v.action, v.reason) == (action, reason)


def test_the_order_list_has_both_kinds():
    ours = [reason == OWN_STATE_REASON for *_, reason in DATA["order"]]
    assert any(ours) and not all(ours)


def in_pieces(*pieces):
    gate = SafetyGate(platform="windows")

    async def go():
        out = []
        for text in pieces:
            cmd = typed(text)
            v = await gate.finalize(cmd, await gate.assess(cmd, under='text area "Terminal"'))
            out.append((v.action, v.reason))
        return out

    return asyncio.run(go())


@pytest.mark.parametrize("last", ["chute\\settings.json", "chute\\settings.json\n"])
def test_a_path_typed_in_pieces_is_refused_at_the_piece_that_completes_it(last):
    first, second = in_pieces("notepad %APPDATA%\\Para", last)
    assert first[0] == "allow"
    assert second == ("deny", OWN_STATE_REASON + TYPED_LINE_NOTE)


def test_another_path_typed_in_pieces_runs():
    assert [action for action, _ in in_pieces("notepad %APPDATA%\\Co", "de\\User\\settings.json")] == ["allow"] * 2


def target(text, **el):
    gate = SafetyGate(platform="windows")
    return asyncio.run(gate.assess(line(text, dict(n=1, **el))))


@pytest.mark.parametrize(
    "text, el",
    [
        ("press #1", dict(role="TabItem", title=SETTINGS)),
        ("press #1", dict(role="Edit", title="File name", value=r"%APPDATA%\Parachute\consent.json")),
        ('type #1 "x"', dict(role="Edit", title="File name", value=r"%APPDATA%\Parachute\consent.json")),
        ("press #1", dict(role="Button", title="OK", dialog=f"Replace {SETTINGS}?")),
    ],
)
def test_a_target_that_names_the_file_is_refused(text, el):
    v = target(text, **el)
    assert (v.action, v.reason) == ("deny", OWN_STATE_TARGET_REASON)


@pytest.mark.parametrize(
    "text, el",
    [
        ('type #1 "x"', dict(role="Edit", title="File name", value=r"%APPDATA%\Code\User\settings.json")),
        ("press #1", dict(role="TabItem", title="settings.json")),
        # Pointing at it is no act.
        ("point #1", dict(role="TabItem", title=SETTINGS)),
    ],
)
def test_a_target_like_it_is_not_refused(text, el):
    assert target(text, **el).action != "deny"


def test_a_click_on_what_lies_there_is_refused():
    gate = SafetyGate(platform="windows")

    def click(value):
        field = dict(n=1, role="Edit", title="File name", value=value, x=4, y=10, w=40, h=6)
        return asyncio.run(gate.assess(parse_line("click 10 12"), targets=[field]))

    v = click(r"%APPDATA%\Parachute\consent.json")
    assert (v.action, v.reason) == ("deny", OWN_STATE_TARGET_REASON)
    assert click(r"%APPDATA%\npm\consent.json").action != "deny"


@pytest.mark.parametrize(
    "allowed, twin",
    [
        ("I packed my parachute. The memory of that jump stays with me.", "look in parachute\\memory"),
        ("Where are the Parachute settings?", "Where is Parachute\\settings.json?"),
        (r"C:\ff\clients\core\src\memory\file.rs", r"C:\parachute\memory\file.rs"),
        (r"%APPDATA%\Code\User\settings.json", r"%APPDATA%\Parachute\settings.json"),
    ],
)
def test_everyday_text_runs(allowed, twin):
    assert not g.names_own_state(allowed)
    # The words of a sentence go on after the name, and it still counts.
    assert g.names_own_state(twin)


def test_the_shared_cases_hold_both_sides():
    """Python and Rust are compared on gate_cases.json; nobody drops these."""
    cases = json.loads((FIXTURES / "gate_cases.json").read_text(encoding="utf-8"))["cases"]
    controls = {allowed for _, allowed, _ in DATA["pairs"]}
    assert sum(c["v"] == ["deny", OWN_STATE_REASON] for c in cases) >= 150
    assert sum(c["v"] is None and c["c"].get("text") in controls for c in cases) >= 150
