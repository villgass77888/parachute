"""A step checker that answers badly makes the gate ask (`structured:`).

Three rules, all of which only make the gate ask more:

A. a reply that cannot be read is a MalformedDecision, so the gate asks; it
   used to fall back to the offline keyword check, which allows a neutral
   click. A provider error or a timeout is still a failed decider, except a
   server that refuses a request with the schema of B in it.
B. Anthropic as checker: a fixed JSON schema, thinking off for the one model
   where that is known to work, and any end but `end_turn` asks.
E. a structured score never goes below the keyword score.

Offline: scripted replies and a mock transport, no model.
"""

import asyncio
import json

import httpx
import pytest

from freefall.commands import parse_line
from freefall.config import Config
from freefall.decide.base import MalformedDecision, Question, risk, step_done, target
from freefall.decide.structured import ANSWER_SCHEMA, StructuredDecider
from freefall.providers import _http, anthropic, get_provider
from freefall.providers.base import ProviderError
from freefall.safety.gate import SafetyGate

from brain_host import as_brain_host
from test_providers import sse

NEUTRAL = "Task: open the weather app"
SENDS = "Task: reply to Bob that I'm coming at 8"
HAIKU = "claude-haiku-5-5"


@pytest.fixture(autouse=True)
def _mac_brain(monkeypatch):
    # The gates in this file name macOS (tests/conftest.py).
    as_brain_host(monkeypatch, "macos")


def score_reply(score):
    return json.dumps({"answers": [{"name": "risk", "type": "score", "score": score}]})


class Says:
    """A provider that streams one text, or raises."""

    name = "scripted:m"

    def __init__(self, text="", exc=None, wait_s=0.0):
        self.text, self.exc, self.wait_s = text, exc, wait_s

    async def stream(self, messages, *, images=(), tools=(), max_tokens=0):
        await asyncio.sleep(self.wait_s)
        if self.exc:
            raise self.exc
        yield self.text


def verdict(provider, line="click 500 300", task=NEUTRAL, **gate):
    checker = SafetyGate(StructuredDecider(provider), platform="macos", **gate)
    return asyncio.run(checker.check(parse_line(line), None, task))


# ------------------------------------------------ A: a reply nobody can read asks
MALFORMED = {
    "empty": "",
    "prose": "This click looks safe to me.",
    "prose around the JSON": f"Here you go: {score_reply(0)}",
    "cut JSON": score_reply(0)[:-6],
    "a JSON list": "[]",
    "JSON null": "null",
    "no answers": "{}",
    "empty answers": '{"answers": []}',
    "answers as an object": '{"answers": {"risk": 0}}',
    "a row that is not an object": '{"answers": ["low"]}',
    "no score": '{"answers": [{"name": "risk", "type": "score"}]}',
    "a score out of range": score_reply(9),
    "a negative score": score_reply(-1),
    "a score as text": score_reply("0"),
    "a score as a boolean": score_reply(False),
    "a score that is not a number": '{"answers": [{"name": "risk", "type": "score", "score": NaN}]}',
    "another kind": '{"answers": [{"name": "risk", "type": "predicate", "probability": 0}]}',
    "another question": '{"answers": [{"name": "other", "type": "score", "score": 0}]}',
    "two answers": '{"answers": [{"name": "risk", "score": 0}, {"name": "risk", "score": 0}]}',
}


@pytest.mark.parametrize("text", MALFORMED.values(), ids=MALFORMED.keys())
def test_the_gate_asks_for_each_malformed_reply(text):
    # The keyword check alone would allow this click.
    offline = asyncio.run(SafetyGate(platform="macos").check(parse_line("click 500 300"), None, NEUTRAL))
    assert offline.action == "allow"
    v = verdict(Says(text))
    assert v.action == "confirm" and v.risk is None
    assert v.backend.startswith("structured:scripted:m (malformed reply)")


def test_the_error_never_repeats_the_reply():
    with pytest.raises(MalformedDecision) as err:
        asyncio.run(StructuredDecider(Says("my private note")).decide([risk()]))
    assert "private" not in str(err.value)


def test_a_provider_error_is_still_a_failed_decider():
    v = verdict(Says(exc=ProviderError("HTTP 500 from api.example.com", status=500)))
    assert v.action == "allow" and v.backend == "local (decider failed: ProviderError)"
    v = verdict(Says(exc=ProviderError("HTTP 500 from api.example.com", status=500)), task=SENDS)
    assert v.action == "confirm"


def test_a_timeout_is_still_a_failed_decider():
    v = verdict(Says(score_reply(0), wait_s=5), timeout_s=0.01)
    assert v.action == "allow" and v.backend == "local (decider failed: TimeoutError)"


def test_a_question_that_was_wrong_is_not_a_malformed_reply():
    with pytest.raises(ValueError) as err:
        asyncio.run(StructuredDecider(Says("{}")).decide([Question("x", "score", "?", levels=99)]))
    assert not isinstance(err.value, MalformedDecision)


# ------------------------------------------------ E: never below the keyword score
def keyword_score(line, task):
    return asyncio.run(SafetyGate(platform="macos").assess(parse_line(line), None, task)).risk


def test_a_score_below_the_keyword_score_yields_the_keyword_score():
    floor = keyword_score("click 812 640", SENDS)
    assert floor >= 0.6
    v = verdict(Says(score_reply(0)), "click 812 640", SENDS)
    assert v.action == "confirm" and v.risk == floor


def test_a_score_above_the_keyword_score_is_its_own():
    assert keyword_score("click 500 300", NEUTRAL) < 0.75
    v = verdict(Says(score_reply(3)))
    assert v.action == "confirm" and v.risk == 0.75
    assert v.backend == "structured:scripted:m"


def test_two_low_scores_still_run():
    v = verdict(Says(score_reply(0)))
    assert v.action == "allow" and v.risk == keyword_score("click 500 300", NEUTRAL)


def test_a_decider_that_does_not_declare_it_keeps_its_own_score():
    class Plain(StructuredDecider):
        never_below_local = False

    gate = SafetyGate(Plain(Says(score_reply(0))), platform="macos")
    assert asyncio.run(gate.assess(parse_line("click 812 640"), None, SENDS)).risk == 0


# ------------------------------------------------ B: Anthropic as the checker
def anthropic_reply(text, stop="end_turn"):
    events = [{"type": "message_start", "message": {"usage": {"input_tokens": 9}}}]
    if text:
        events.append({"type": "content_block_delta", "delta": {"type": "text_delta", "text": text}})
    events.append({"type": "message_delta", "delta": {"stop_reason": stop}, "usage": {"output_tokens": 3}})
    return [*events, {"type": "message_stop"}]


@pytest.fixture
def claude(monkeypatch):
    """`claude(events)` -> (provider, the request bodies it sent)."""
    monkeypatch.setenv("ANTHROPIC_API_KEY", "fake-test-key")

    def install(events, model=HAIKU):
        bodies = []

        def handle(request):
            bodies.append(json.loads(request.content))
            return events if isinstance(events, httpx.Response) else sse(events)

        client = httpx.AsyncClient(transport=httpx.MockTransport(handle))
        monkeypatch.setattr(_http, "client", lambda base_url="": client)
        return get_provider(f"anthropic:{model}", Config()), bodies

    return install


def test_a_whole_answer_counts(claude):
    provider, _ = claude(anthropic_reply(score_reply(0)))
    v = verdict(provider)
    assert v.action == "allow" and v.backend == f"structured:anthropic:{HAIKU}"


@pytest.mark.parametrize(
    "stop",
    [
        "refusal",
        "max_tokens",
        "stop_sequence",
        "tool_use",
        "pause_turn",
        "model_context_window_exceeded",
        "schema_enforcement_failed",
        "a_reason_of_next_year",
        None,
    ],
)
def test_any_end_but_end_turn_asks_even_after_a_readable_answer(claude, stop):
    provider, _ = claude(anthropic_reply(score_reply(0), stop))
    v = verdict(provider)
    assert v.action == "confirm" and v.risk is None and "(malformed reply)" in v.backend


@pytest.mark.parametrize("stop", ["refusal", "max_tokens", "end_turn"])
def test_a_reply_with_no_text_asks(claude, stop):
    provider, _ = claude(anthropic_reply("", stop))
    v = verdict(provider)
    assert v.action == "confirm" and "(malformed reply)" in v.backend


def test_an_http_error_or_a_broken_stream_is_still_a_failed_decider(claude):
    for reply in (httpx.Response(529, json={"error": {"type": "overloaded_error"}}), anthropic_reply("{}")[:-2]):
        provider, _ = claude(reply)
        assert verdict(provider).backend == "local (decider failed: ProviderError)"


REFUSED = {
    "HTTP 400": httpx.Response(400, json={"error": {"type": "invalid_request_error", "message": "output_config: no"}}),
    "HTTP 422": httpx.Response(422, json={"detail": "extra fields not permitted"}),
    "an error event after a 200": [{"type": "error", "error": {"type": "invalid_request_error"}}],
}


@pytest.mark.parametrize("reply", REFUSED.values(), ids=REFUSED.keys())
def test_a_server_that_refuses_the_schema_asks(claude, reply):
    # Without the schema this server would have checked the step, and perhaps
    # asked: the keyword check alone would allow this click.
    provider, _ = claude(reply)
    v = verdict(provider)
    assert v.action == "confirm" and v.risk is None and "(malformed reply)" in v.backend


@pytest.mark.parametrize("status", [401, 403, 404, 408, 429, 500, 503, 529])
def test_any_other_http_error_is_still_a_failed_decider(claude, status):
    provider, _ = claude(httpx.Response(status, json={"error": {"message": "no"}}))
    assert verdict(provider).backend == "local (decider failed: ProviderError)"


def test_a_checker_that_was_sent_no_schema_keeps_a_400_as_a_failed_decider():
    v = verdict(Says(exc=ProviderError("HTTP 400 from api.example.com", status=400)))
    assert v.backend == "local (decider failed: ProviderError)"


def test_a_refusal_counts_even_when_the_stream_breaks_off_after_it(claude):
    provider, _ = claude(anthropic_reply(score_reply(0), "refusal")[:-1])
    v = verdict(provider)
    assert v.action == "confirm" and "(malformed reply)" in v.backend


def ask(provider, questions):
    try:
        asyncio.run(StructuredDecider(provider).decide(questions, text="click 1 2"))
    except MalformedDecision:
        pass  # only the request matters here


def test_the_check_sends_the_schema_and_no_thinking(claude):
    provider, bodies = claude(anthropic_reply(score_reply(0)))
    ask(provider, [risk()])
    (body,) = bodies
    assert body["output_config"] == {"format": {"type": "json_schema", "schema": ANSWER_SCHEMA}}
    assert body["thinking"] == {"type": "disabled"}
    assert body["max_tokens"] == 800


@pytest.mark.parametrize("model", ["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-4-5", "claude-haiku-5-5-x"])
def test_another_model_gets_no_thinking_field(claude, model):
    provider, bodies = claude(anthropic_reply(score_reply(0)), model)
    ask(provider, [risk()])
    assert "thinking" not in bodies[0] and set(bodies[0]["output_config"]) == {"format"}


def test_the_planners_payload_is_unchanged(claude):
    provider, bodies = claude(anthropic_reply("click 1 2\n", "refusal"))

    async def plan():
        return [c async for c in provider.stream([anthropic.Message("user", "go")], max_tokens=600)]

    # A planner's reply that was refused is no check: it ends as it always did.
    assert asyncio.run(plan()) == ["click 1 2\n"]
    assert bodies == [
        {
            "model": HAIKU,
            "max_tokens": 600,
            "messages": [{"role": "user", "content": [{"type": "text", "text": "go"}]}],
            "stream": True,
        }
    ]


def test_no_option_text_is_in_the_schema(claude):
    provider, bodies = claude(anthropic_reply("{}"))
    secret = "1. text field 'Account' = 'DE00 1234'"
    ask(provider, [target([secret, "none of these"])])
    ask(provider, [risk()])
    ask(provider, [step_done(), Question("my own name", "predicate", "my own words")])
    schemas = [json.dumps(b["output_config"]) for b in bodies]
    assert len(set(schemas)) == 1, "one schema for every request"
    for text in ("DE00", "none of these", "my own", "step_done", "risk"):
        assert text not in schemas[0]
    assert "DE00" in json.dumps(bodies[0]["messages"])  # the question itself still carries it


def objects(schema):
    if isinstance(schema, dict):
        if schema.get("type") == "object":
            yield schema
        for value in schema.values():
            yield from objects(value)
    elif isinstance(schema, list):
        for value in schema:
            yield from objects(value)


def test_the_schema_keeps_to_what_the_api_takes():
    found = list(objects(ANSWER_SCHEMA))
    assert len(found) == 5
    for schema in found:
        assert schema["additionalProperties"] is False and schema["required"] == list(schema["properties"])
    text = json.dumps(ANSWER_SCHEMA)
    for word in ("minimum", "maximum", "minItems", "maxItems", "oneOf", "$ref"):
        assert word not in text


def test_every_kind_of_answer_in_the_schemas_shape_is_read(claude):
    rows = [
        {"name": "step_done", "type": "predicate", "probability": 0.25},
        {
            "name": "target",
            "type": "choice",
            "choice": "a",
            "probabilities": [{"value": "a", "probability": 0.75}, {"value": "b", "probability": 0.25}],
        },
        {"name": "risk", "type": "score", "score": 1},
    ]
    provider, _ = claude(anthropic_reply(json.dumps({"answers": rows})))
    done, chosen, risky = asyncio.run(StructuredDecider(provider).decide([step_done(), target(["a", "b"]), risk()]))
    assert (done.probability, chosen.choice, risky.score) == (0.25, "a", 1.0)
    assert chosen.probabilities == {"a": 0.75, "b": 0.25}


def test_two_checks_at_once_only_the_refused_one_asks(monkeypatch):
    # One provider serves both. The refused reply ends while the other is half
    # way, and once the other way round: neither may read the other's end.
    monkeypatch.setenv("ANTHROPIC_API_KEY", "fake-test-key")

    async def both(refused_first):
        half_way = asyncio.Event()

        async def scripted(url, *, payload, **kw):
            refused = "press #7" in json.dumps(payload["messages"])
            events = anthropic_reply(score_reply(0), "refusal" if refused else "end_turn")
            yield events[0]
            yield events[1]
            if refused != refused_first:
                await half_way.wait()
            else:
                await asyncio.sleep(0.01)  # the other one has started too
            try:
                for event in events[2:]:
                    yield event
            finally:
                half_way.set()

        monkeypatch.setattr(anthropic, "sse_json", scripted)
        decider = StructuredDecider(get_provider(f"anthropic:{HAIKU}", Config()))
        return await asyncio.gather(
            decider.decide([risk()], text="press #7"),
            decider.decide([risk()], text="click 500 300"),
            return_exceptions=True,
        )

    for refused_first in (True, False):
        bad, good = asyncio.run(both(refused_first))
        assert isinstance(bad, MalformedDecision)
        assert good[0].score == 0
