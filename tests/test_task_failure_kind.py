"""A failed task says what failed in one stable word (`failure` in the
`error` event), so the app can offer the button that mends it: "Change the key",
"Pick a model" or "Retry". The message and the code stay as they were, and an
event without it reads as "failed". Offline: a fake planner, no model."""

import asyncio
import json
from types import SimpleNamespace

import httpx
import pytest

from freefall.brain import RunResult
from freefall.config import Config
from freefall.providers import _http, get_provider
from freefall.providers.base import Message, ProviderError, failure_kind, next_step
from freefall.server.session import Session

import test_brain
from test_model_blip_retry import run
from test_protocol_spec import FakeWS, envelope, errors
from test_task_failure_messages import finish

KINDS = [
    (401, "key_refused"),
    (403, "key_refused"),
    (404, "model_unknown"),
    (429, "busy"),
    (400, "failed"),
    (500, "failed"),
    (503, "failed"),
]


@pytest.mark.parametrize("status, kind", KINDS)
def test_the_status_names_the_kind(status, kind):
    assert failure_kind(ProviderError("x", status=status)) == kind
    assert failure_kind(ProviderError(f"HTTP {status} from api.example.com")) == kind  # an adapter that sets none


def test_anything_without_a_status_is_failed():
    for exc in (ProviderError("the planner returned no text"), httpx.ReadTimeout("slow"), ValueError("HTTP 401")):
        assert failure_kind(exc) == "failed"


def google_says(monkeypatch, message):
    """The error the real Gemini adapter raises for a 400 with this message."""
    monkeypatch.setenv("GEMINI_API_KEY", "fake-test-key")
    body = {"error": {"code": 400, "message": message, "status": "INVALID_ARGUMENT"}}
    client = httpx.AsyncClient(transport=httpx.MockTransport(lambda r: httpx.Response(400, json=body)))
    monkeypatch.setattr(_http, "client", lambda base_url="": client)

    async def go():
        async for _ in get_provider("gemini:gemini-4-hydrogen", Config()).stream([Message("user", "hi")]):
            pass

    with pytest.raises(ProviderError) as err:
        asyncio.run(go())
    return err.value


@pytest.mark.parametrize(
    "message",
    [
        "API key not valid. Please pass a valid API key.",
        "API Key not found. Please pass a valid API key.",
        "API key expired. Please renew the API key.",
    ],
)
def test_googles_400_for_a_wrong_key_is_a_refused_key(monkeypatch, message):
    exc = google_says(monkeypatch, message)
    assert exc.status == 400
    assert failure_kind(exc) == "key_refused" and next_step(exc).startswith("Re-enter the key")


def test_googles_other_400s_do_not_blame_the_key(monkeypatch):
    exc = google_says(monkeypatch, 'Unknown name "thinkingLevel": Cannot find field.')
    assert failure_kind(exc) == "failed" and next_step(exc) is None


def test_those_words_with_another_status_do_not_blame_the_key():
    assert failure_kind(ProviderError("HTTP 500 from x: API key not valid", status=500)) == "failed"


def test_the_outermost_status_names_the_kind():
    outer = ProviderError("HTTP 500 from api.example.com", status=500)
    outer.__cause__ = ProviderError("HTTP 401 from api.example.com", status=401)
    assert failure_kind(outer) == "failed"


def test_the_cause_counts_when_the_error_was_wrapped():
    try:
        try:
            raise ProviderError("x", status=401)
        except ProviderError as exc:
            raise RuntimeError("planning failed") from exc
    except RuntimeError as exc:
        assert failure_kind(exc) == "key_refused"


@pytest.mark.parametrize("status, kind", KINDS)
def test_a_run_that_ends_in_a_model_error_carries_the_kind(status, kind):
    exc = ProviderError(f"HTTP {status} from api.example.com: no", status=status)
    result, *_ = run(exc, exc)  # a busy server is asked once more
    assert result.status == "error" and result.failure == kind


def test_a_failure_that_is_not_the_models_never_blames_the_key():
    # The dispatcher failed, with an error that looks like a refused key (a
    # grounder or a checker has its own key): the planner's key is fine.
    brain, *_ = test_brain._live("click 1 1\n", max_turns=1)

    async def broken(*args, **kw):
        raise ProviderError("HTTP 401 from api.example.com", status=401)

    brain.gate.assess = broken
    result = asyncio.run(brain.run("open the report"))
    assert result.status == "error" and result.failed_model == ""
    assert result.failure == "failed"


def test_the_event_carries_the_kind_beside_the_same_message():
    result = RunResult("error", error="HTTP 401 from api.example.com: no", failed_model="anthropic:m")
    before, notes, _ = finish(result)
    result.failure = "key_refused"
    after, notes_after, _ = finish(result)
    assert after == [{**before[0], "failure": "key_refused"}] and notes == notes_after


def test_a_run_that_names_no_failure_sends_no_kind():
    for status in ("error", "max_turns", "timeout", "stuck", "unverified"):
        (event,), *_ = finish(RunResult(status, error="x"))
        assert set(event) == {"code", "message"}, status


def refused_key_event(monkeypatch):
    """The `error` event of a task whose key Anthropic refuses, with the real
    adapter, brain, session and `emit` between the reply and the event."""
    monkeypatch.setenv("ANTHROPIC_API_KEY", "fake-test-key")
    body = {"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}
    client = httpx.AsyncClient(transport=httpx.MockTransport(lambda r: httpx.Response(401, json=body)))
    monkeypatch.setattr(_http, "client", lambda base_url="": client)

    async def go():
        brain, *_ = test_brain.make("", max_turns=1)
        brain.provider = get_provider("anthropic:claude-haiku-5-5", Config())
        session = Session(Config())
        session.ws = FakeWS()
        task = session.tasks.add("open my mail", activate=True)
        session.current = task.id
        try:
            await session.plan(SimpleNamespace(run=brain.run, cfg=SimpleNamespace(guide=False), said=[]), task)
            return [e for e in session.ws.text if e["type"] == "error"]
        finally:
            await session.close()
            await client.aclose()

    return asyncio.run(go())


def test_a_refused_key_reaches_the_app_as_key_refused(monkeypatch):
    (sent,) = refused_key_event(monkeypatch)
    assert errors(sent) == []
    event = sent["data"]
    assert event["code"] == "error" and event["failure"] == "key_refused"
    assert "anthropic:claude-haiku-5-5" in event["message"] and "HTTP 401" in event["message"]
    assert "fake-test-key" not in json.dumps(sent)


def test_an_event_of_an_older_brain_is_still_valid():
    assert errors(envelope("error", {"code": "error", "message": "x"})) == []
