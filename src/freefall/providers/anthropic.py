"""Anthropic Messages API (streaming SSE) over httpx."""

from __future__ import annotations

from typing import AsyncIterator, Sequence

from ..decide.base import MalformedDecision
from ._http import sse_json
from .base import Frame, Message, ProviderError, StreamTiming, ToolSpec, with_headroom

API_VERSION = "2023-06-01"
# Models a checker request turns thinking off for: it counts against
# max_tokens and the gate waits 2.5 s. Most other models answer HTTP 400 to
# `disabled` or were never tried, so no other model gets the field.
CHECKER_THINKING_OFF = frozenset({"claude-haiku-5-5"})


def build_payload(model: str, messages: list[Message], images: Sequence[Frame], max_tokens: int) -> dict:
    system = "\n\n".join(m.content for m in messages if m.role == "system")
    convo: list[dict] = []
    for m in messages:
        if m.role == "system":
            continue
        convo.append({"role": m.role, "content": [{"type": "text", "text": m.content}]})
    if images:
        if not convo or convo[-1]["role"] != "user":
            convo.append({"role": "user", "content": []})
        blocks = [
            {"type": "image", "source": {"type": "base64", "media_type": f.mime, "data": f.b64()}} for f in images
        ]
        # Images before the text of the last user turn, as Anthropic recommends.
        convo[-1]["content"] = blocks + convo[-1]["content"]
    payload = {"model": model, "max_tokens": max_tokens, "messages": convo, "stream": True}
    if system:
        payload["system"] = system
    return payload


def checker_fields(model: str, schema: dict) -> dict:
    """What a checker request adds to the payload: the reply is JSON with this
    schema, and thinking is off where that is known to work."""
    fields: dict = {"output_config": {"format": {"type": "json_schema", "schema": schema}}}
    if model in CHECKER_THINKING_OFF:
        fields["thinking"] = {"type": "disabled"}
    return fields


class AnthropicProvider:
    supports_images = True
    supports_audio_in = False
    takes_headroom = True  # thinking counts against max_tokens
    takes_answer_schema = True

    def __init__(self, model: str, api_key: str | None, base_url: str):
        self.model = model
        self.name = f"anthropic:{model}"
        self._key = api_key
        self.base_url = base_url
        self.timing = StreamTiming()

    async def stream(
        self,
        messages: list[Message],
        *,
        images: Sequence[Frame] = (),
        tools: Sequence[ToolSpec] = (),
        max_tokens: int = 800,
        headroom: bool = False,
        answer_schema: dict | None = None,
    ) -> AsyncIterator[str]:
        """`headroom`: a planner turn, with room to think. `answer_schema`: a
        checker request. There any end but `end_turn` (a refusal, the token
        limit, ...) raises MalformedDecision from inside this stream:
        `self.timing` belongs to the newest call, so two checks at once could
        read each other's flag there."""
        if not self._key:
            raise ProviderError("no Anthropic API key (set ANTHROPIC_API_KEY)")
        self.timing = StreamTiming()
        headers = {"x-api-key": self._key, "anthropic-version": API_VERSION, "content-type": "application/json"}
        payload = build_payload(self.model, messages, images, with_headroom(max_tokens) if headroom else max_tokens)
        checking = answer_schema is not None
        if checking:
            payload.update(checker_fields(self.model, answer_schema))
        ended = None  # why this reply stopped, for a check
        async for ev in sse_json(
            f"{self.base_url}/messages",
            headers=headers,
            payload=payload,
            timing=self.timing,
            base_url=self.base_url,
            model_spec=self.name,
        ):
            kind = ev.get("type")
            if kind == "content_block_delta":
                delta = ev.get("delta")
                if not isinstance(delta, dict):
                    raise ProviderError("Anthropic sent an invalid content block delta")
                if delta.get("type") != "text_delta":
                    continue
                text = delta.get("text")
                if not isinstance(text, str):
                    raise ProviderError("Anthropic sent an invalid content block delta")
                if text:
                    self.timing.mark_token()
                    yield text
            elif kind == "message_start":
                usage = ev.get("message", {}).get("usage", {})
                self.timing.input_tokens = usage.get("input_tokens")
            elif kind == "message_delta":
                self.timing.output_tokens = ev.get("usage", {}).get("output_tokens")
                stop = (ev.get("delta") or {}).get("stop_reason")
                if stop == "max_tokens":
                    self.timing.truncated = True
                ended = stop or ended
                if checking and stop not in (None, "end_turn"):
                    raise MalformedDecision("Anthropic ended the check without a full answer")
            elif kind == "error":
                what = ev.get("error", {}).get("type", "unknown")
                # A refused request can also come after a 200: the same status.
                raise ProviderError(f"Anthropic error: {what}", status=400 if what == "invalid_request_error" else None)
            elif kind == "message_stop":
                if checking and ended != "end_turn":
                    raise MalformedDecision("Anthropic did not say how the check ended")
                self.timing.mark_done()
                return
        raise ProviderError("Anthropic stream ended before message_stop")


def create(model: str, config) -> AnthropicProvider:
    return AnthropicProvider(model, config.api_key("anthropic"), config.base_url("anthropic"))
