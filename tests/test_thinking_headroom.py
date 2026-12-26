"""A planner turn gets room to think; no other request does.

Thinking counts against the output limit of a request. OpenAI's and
Anthropic's adapters sent the brain's 600 tokens as they were, so a model that
thinks could spend the whole turn on it. The planner's turns now carry
THINKING_HEADROOM on top, the room Gemini's adapter already gave. No thinking
or effort field is sent. The test ping, the grounder and the checker keep the
small limits they ask for. Offline: every reply comes from a mock transport.
"""

import asyncio
import json

import httpx
import pytest

from freefall import cli
from freefall.config import Config
from freefall.decide.base import risk
from freefall.decide.structured import StructuredDecider
from freefall.live.resolve import ProviderGrounder
from freefall.providers import _http, gemini, get_provider
from freefall.providers.base import MAX_OUTPUT_CAP, THINKING_HEADROOM, with_headroom
from freefall.types import Frame

import test_brain

FRAME = Frame(b"jpg", 1280, 831, 0.0)
ANTHROPIC, OPENAI = "anthropic:claude-haiku-5-5", "openai:gpt-6-luna"
LIMIT = {ANTHROPIC: "max_tokens", OPENAI: "max_output_tokens"}


def reply(spec, text):
    """One whole streamed reply of this vendor that says `text`."""
    if spec == ANTHROPIC:
        events = [
            {"type": "content_block_delta", "delta": {"type": "text_delta", "text": text}},
            {"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 4}},
            {"type": "message_stop"},
        ]
    else:
        events = [
            {"type": "response.output_text.delta", "delta": text},
            {"type": "response.completed", "response": {}},
        ]
    body = "".join(f"data: {json.dumps(e)}\n\n" for e in events)
    return httpx.Response(200, content=body.encode(), headers={"content-type": "text/event-stream"})


@pytest.fixture
def sent(monkeypatch):
    """Answers both vendors in memory and collects the request bodies."""
    monkeypatch.setenv("ANTHROPIC_API_KEY", "fake-test-key")
    monkeypatch.setenv("OPENAI_API_KEY", "fake-test-key")
    real, bodies = httpx.AsyncClient, []

    def install(spec, text):
        def handle(request):
            bodies.append(json.loads(request.content))
            return reply(spec, text)

        def client(**kw):
            return real(transport=httpx.MockTransport(handle))

        monkeypatch.setattr(httpx, "AsyncClient", client)  # openai_responses opens its own
        monkeypatch.setattr(_http, "client", lambda base_url="": client())
        return bodies

    return install


def plan(spec, max_tokens=600):
    brain, *_ = test_brain.make("", max_turns=1, max_tokens=max_tokens)
    brain.provider = get_provider(spec, Config())
    return asyncio.run(brain.run("open the report"))


def test_the_room_is_one_shared_number():
    assert THINKING_HEADROOM == 2048
    assert gemini.THINKING_HEADROOM is THINKING_HEADROOM
    assert with_headroom(600) == gemini.output_budget(600, None) == 2648


def test_the_room_never_asks_for_more_than_a_model_can_write():
    assert with_headroom(MAX_OUTPUT_CAP - 10) == MAX_OUTPUT_CAP
    assert with_headroom(MAX_OUTPUT_CAP + 100) == MAX_OUTPUT_CAP + 100


@pytest.mark.parametrize("spec", [ANTHROPIC, OPENAI])
def test_a_planner_turn_carries_the_room_and_no_new_field(sent, spec):
    bodies = sent(spec, 'done "ok"\n')
    plan(spec)
    body = bodies[0]
    assert body[LIMIT[spec]] == 600 + THINKING_HEADROOM
    known = {
        ANTHROPIC: {"model", "max_tokens", "messages", "stream", "system"},
        OPENAI: {"model", "input", "stream", "store", "max_output_tokens"},
    }[spec]
    assert set(body) == known


@pytest.mark.parametrize("spec", [ANTHROPIC, OPENAI])
def test_the_ping_keeps_its_20_tokens(sent, spec):
    bodies = sent(spec, "ok")
    ok, message = asyncio.run(cli._ping(spec, Config()))
    assert ok, message
    assert bodies[0][LIMIT[spec]] == 20


@pytest.mark.parametrize("spec", [ANTHROPIC, OPENAI])
def test_the_grounder_keeps_its_200_tokens(sent, spec):
    bodies = sent(spec, "click 10 20\n")
    assert asyncio.run(ProviderGrounder(spec, Config()).locate("Save", FRAME)) == (10, 20)
    assert bodies[0][LIMIT[spec]] == 200


@pytest.mark.parametrize("spec", [ANTHROPIC, OPENAI])
def test_the_checker_keeps_its_800_tokens(sent, spec):
    bodies = sent(spec, '{"answers":[{"name":"risk","type":"score","score":0}]}')
    asyncio.run(StructuredDecider(get_provider(spec, Config())).decide([risk()], text="click 1 2"))
    assert bodies[0][LIMIT[spec]] == 800


def test_a_provider_that_does_not_know_the_room_is_not_asked_for_it():
    brain, provider, *_ = test_brain.make('done "ok"\n', max_turns=1)
    assert not getattr(provider, "takes_headroom", False)
    asyncio.run(brain.run("open the report"))  # FakeProvider.stream takes no `headroom`: it would raise
    assert len(provider.calls) == 1
