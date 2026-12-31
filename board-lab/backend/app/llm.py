from __future__ import annotations

import json
import math
import os
import re
import time
from typing import Any
from urllib.parse import urlparse

from openai import APIStatusError, AsyncOpenAI

from .models import AgentConfig


class ContextOverflowError(RuntimeError):
    """Raised when the LLM backend rejects a prompt for exceeding the context window."""


_OVERFLOW_PATTERNS = (
    "context_length_exceeded",
    "maximum context length",
    "too many tokens",
    "prompt is too long",
    "exceeds the context",
    "context window",
    "n_ctx",
    "input is too long",
)


def estimate_tokens(text: str) -> int:
    """Conservative token estimator (avoids undercounting CJK/Kana/Hangul)."""
    if not text:
        return 0
    non_ascii = 0
    ascii_chars = 0
    for ch in text:
        if ord(ch) > 127:
            non_ascii += 1
        else:
            ascii_chars += 1
    return int(math.ceil(non_ascii * 1.2 + ascii_chars * 0.32 + 8))


def _is_context_overflow_message(msg: str) -> bool:
    low = (msg or "").lower()
    return any(p in low for p in _OVERFLOW_PATTERNS)


def _try_parse_json(s: str) -> dict[str, Any] | None:
    """Try strict json.loads, then retry with trailing commas stripped."""
    for candidate in (s, re.sub(r",(\s*[}\]])", r"\1", s)):
        try:
            parsed = json.loads(candidate)
            if isinstance(parsed, dict):
                return parsed
        except json.JSONDecodeError:
            continue
    return None


def _salvage_truncated_json(text: str) -> dict[str, Any] | None:
    """Recover completed top-level op objects when LLM output hits num_predict mid-JSON."""
    ops_match = re.search(r'"ops"\s*:\s*\[', text)
    if not ops_match:
        return None
    arr_start = ops_match.end()
    ops: list[dict[str, Any]] = []
    i = arr_start
    n = len(text)
    in_str = False
    esc = False
    depth = 0
    obj_start = -1

    while i < n:
        ch = text[i]
        if in_str:
            if esc:
                esc = False
            elif ch == "\\":
                esc = True
            elif ch == '"':
                in_str = False
            i += 1
            continue
        if ch == '"':
            in_str = True
        elif ch == "{":
            if depth == 0:
                obj_start = i
            depth += 1
        elif ch == "}":
            if depth > 0:
                depth -= 1
                if depth == 0 and obj_start != -1:
                    chunk = text[obj_start : i + 1]
                    obj = _try_parse_json(chunk)
                    if obj is not None:
                        ops.append(obj)
                    obj_start = -1
        elif ch == "]" and depth == 0:
            break
        i += 1

    if not ops:
        return None
    phase_match = re.search(r'"phase"\s*:\s*"([^"]+)"', text[: ops_match.start()])
    out: dict[str, Any] = {"ops": ops}
    if phase_match:
        out["phase"] = phase_match.group(1)
    return out


def extract_json_object(raw: str) -> dict[str, Any]:
    """Robustly parse a JSON object even if wrapped in fences, <think>, trailing commas, or truncated."""
    text = raw.strip()
    text = re.sub(r"<think>.*?</think>", "", text, flags=re.DOTALL).strip()
    # Direct parse (with trailing comma tolerance)
    parsed = _try_parse_json(text)
    if parsed is not None:
        return parsed
    # Fenced code block
    m = re.search(r"```(?:json)?\s*(\{.*)\s*```", text, flags=re.DOTALL)
    if m:
        inner = m.group(1).strip()
        parsed = _try_parse_json(inner) or _salvage_truncated_json(inner)
        if parsed is not None:
            return parsed
    # Outermost braces fallback
    start = text.find("{")
    end = text.rfind("}")
    if start != -1 and end > start:
        slice_txt = text[start : end + 1]
        parsed = _try_parse_json(slice_txt)
        if parsed is not None:
            return parsed
    # Truncation salvage (when output stops mid-ops array)
    if start != -1:
        salvaged = _salvage_truncated_json(text[start:])
        if salvaged is not None:
            return salvaged
    raise ValueError(f"无法从模型输出解析 JSON：{text[:200]}")


def _resolve_openai_base_url(cfg: AgentConfig) -> str:
    base = (cfg.base_url or "http://127.0.0.1:11434").rstrip("/")
    if cfg.provider == "ollama":
        return base if base.endswith("/v1") else f"{base}/v1"
    parsed = urlparse(base)
    if not parsed.path or parsed.path == "/":
        return f"{base}/v1"
    return base


def _make_client(cfg: AgentConfig, timeout: float = 90.0) -> AsyncOpenAI:
    key = (cfg.api_key or "").strip()
    if not key:
        if cfg.provider == "ollama":
            key = "ollama"
        else:
            key = os.environ.get("OPENAI_API_KEY") or "sk-local"
    return AsyncOpenAI(
        base_url=_resolve_openai_base_url(cfg),
        api_key=key,
        timeout=timeout,
        max_retries=0,
    )


async def list_ollama_models(base_url: str = "http://127.0.0.1:11434") -> list[str]:
    try:
        async with _make_client(AgentConfig(provider="ollama", base_url=base_url), timeout=3.0) as client:
            page = await client.models.list()
            return [m.id for m in page.data if getattr(m, "id", None)]
    except Exception:
        return []


async def _post_llm_chat(
    cfg: AgentConfig,
    system_prompt: str,
    user_prompt: str,
    max_tokens: int,
    temperature: float,
) -> tuple[str, str | None]:
    ctx_win = max(2048, min(32768, int(getattr(cfg, "context_window", 8192) or 8192)))
    kwargs: dict[str, Any] = {
        "model": cfg.model,
        "temperature": temperature,
        "max_tokens": max_tokens,
        "response_format": {"type": "json_object"},
        "messages": [
            {"role": "system", "content": system_prompt},
            {"role": "user", "content": user_prompt},
        ],
    }
    if cfg.provider == "ollama":
        # Verified live on Ollama /v1/chat/completions: `think: false` is ignored,
        # while `reasoning_effort: "none"` disables thinking cleanly.
        extra: dict[str, Any] = {"options": {"num_ctx": ctx_win}}
        if not cfg.think:
            extra["reasoning_effort"] = "none"
        kwargs["extra_body"] = extra

    try:
        async with _make_client(cfg, timeout=90.0) as client:
            resp = await client.chat.completions.create(**kwargs)
    except APIStatusError as exc:
        if exc.status_code in (400, 413, 422, 500) and _is_context_overflow_message(str(exc)):
            raise ContextOverflowError(str(exc)[:300]) from exc
        raise

    choice = resp.choices[0]
    raw = choice.message.content or ""
    return raw, choice.finish_reason


async def call_llm_json(
    cfg: AgentConfig,
    system_prompt: str,
    user_prompt: str,
    max_tokens: int = 1536,
) -> tuple[dict[str, Any], str, int]:
    t0 = time.perf_counter()
    raw, _done_reason = await _post_llm_chat(cfg, system_prompt, user_prompt, max_tokens, cfg.temperature)
    try:
        parsed = extract_json_object(raw)
        latency_ms = int((time.perf_counter() - t0) * 1000)
        return parsed, raw, latency_ms
    except ContextOverflowError:
        raise
    except (ValueError, json.JSONDecodeError):
        retry_prompt = (
            f"{user_prompt}\n"
            "Output compact single-line valid JSON only (no indentation, no newlines inside JSON)."
        )
        raw2, _ = await _post_llm_chat(
            cfg,
            system_prompt,
            retry_prompt,
            max(max_tokens, 2048),
            0.05,
        )
        parsed2 = extract_json_object(raw2)
        latency_ms = int((time.perf_counter() - t0) * 1000)
        return parsed2, raw2, latency_ms
