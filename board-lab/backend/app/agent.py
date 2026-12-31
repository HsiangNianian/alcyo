from __future__ import annotations

import re
import uuid
from dataclasses import dataclass, field
from typing import Any

from .board_state import BoardEngine, evaluate_board
from .llm import ContextOverflowError, call_llm_json, estimate_tokens
from .models import (
    AgentConfig,
    QualityReport,
    SessionView,
    TurnTrace,
    Utterance,
)
from .prompts import (
    CONSOLIDATE_PROMPT,
    CONSOLIDATE_PROMPT_ZH,
    DEFAULT_SYSTEM_PROMPT,
    DEFAULT_SYSTEM_PROMPT_ZH,
)

_CJK_RE = re.compile(r"[\u4e00-\u9fff]")
_KANA_RE = re.compile(r"[\u3040-\u30ff]")
_HANGUL_RE = re.compile(r"[\uac00-\ud7af]")
_ASCII_LETTER_RE = re.compile(r"[A-Za-z]")
_SENTENCE_SPLIT_RE = re.compile(r"(?<=[。！？.!?\n])")
_BUILTIN_DEFAULT_PROMPTS = {DEFAULT_SYSTEM_PROMPT.strip(), DEFAULT_SYSTEM_PROMPT_ZH.strip()}
_ROLLING_SUMMARY_MAX_CHARS = 480
_ROLLING_SNIPPET_MAX_CHARS = 56
_MAX_UTTERANCE_CHUNK_CHARS = 900

_BACKCHANNEL_RE = re.compile(
    r"^(?:[\s嗯啊哦呃哎哈呀好对是行的了呢吧么，。,.！？!?~～]+|(?:ok|okay|yeah|yep|yup|uh-huh|mhm|right|sure)[\s,.!?]*)+$",
    re.IGNORECASE,
)


def is_backchannel(text: str) -> bool:
    s = text.strip()
    if len(s) <= 1:
        return True
    if len(s) <= 10 and _BACKCHANNEL_RE.match(s):
        return True
    return False


def split_long_utterance(text: str, max_chars: int = _MAX_UTTERANCE_CHUNK_CHARS) -> list[str]:
    """Split oversized pasted/transcribed utterances cleanly on sentence boundaries."""
    s = text.strip()
    if len(s) <= max_chars:
        return [s] if s else []
    sentences = [part.strip() for part in _SENTENCE_SPLIT_RE.split(s) if part.strip()]
    chunks: list[str] = []
    cur = ""
    for sent in sentences:
        if len(sent) > max_chars:
            if cur:
                chunks.append(cur)
                cur = ""
            pos = 0
            while pos < len(sent):
                end = min(len(sent), pos + max_chars)
                if end < len(sent):
                    ws = sent.rfind(" ", pos + int(max_chars * 0.6), end)
                    if ws > pos:
                        end = ws
                piece = sent[pos:end].strip()
                if piece:
                    chunks.append(piece)
                pos = end
            continue
        candidate = f"{cur} {sent}".strip() if cur else sent
        if len(candidate) <= max_chars:
            cur = candidate
        else:
            if cur:
                chunks.append(cur)
            cur = sent
    if cur:
        chunks.append(cur)
    return chunks


@dataclass
class Session:
    id: str
    engine: BoardEngine = field(default_factory=BoardEngine)
    transcript: list[Utterance] = field(default_factory=list)
    traces: list[TurnTrace] = field(default_factory=list)
    config: AgentConfig = field(
        default_factory=lambda: AgentConfig(system_prompt=DEFAULT_SYSTEM_PROMPT)
    )
    scenario_id: str | None = None
    replay_index: int = 0
    active_turns_since_tidy: int = 0
    rolling_summary: str = ""
    _rolled_count: int = 0

    def to_view(self) -> SessionView:
        quality: QualityReport = evaluate_board(self.engine.state, self.traces)
        return SessionView(
            id=self.id,
            scenario_id=self.scenario_id,
            replay_index=self.replay_index,
            board=self.engine.state,
            transcript=self.transcript,
            traces=self.traces,
            quality=quality,
            config=self.config,
        )

    def reset_board_keep_config(self) -> None:
        self.engine = BoardEngine()
        self.transcript = []
        self.traces = []
        self.replay_index = 0
        self.active_turns_since_tidy = 0
        self.rolling_summary = ""
        self._rolled_count = 0


def _update_rolling_summary(session: Session) -> None:
    """Fold older non-backchannel turns outside recent[-5:] into a bounded zero-LLM digest."""
    cutoff = max(0, len(session.transcript) - 5)
    if cutoff <= session._rolled_count:
        return
    lines = [ln for ln in session.rolling_summary.splitlines() if ln.strip()]
    for u in session.transcript[session._rolled_count : cutoff]:
        if is_backchannel(u.text):
            continue
        snippet = re.sub(r"\s+", " ", u.text).strip()
        if len(snippet) > _ROLLING_SNIPPET_MAX_CHARS:
            snippet = snippet[: _ROLLING_SNIPPET_MAX_CHARS - 1].rstrip() + "…"
        lines.append(f"[{u.speaker}] {snippet}")
    session._rolled_count = cutoff
    while len(lines) > 1 and len("\n".join(lines)) > _ROLLING_SUMMARY_MAX_CHARS:
        lines.pop(0)
    joined = "\n".join(lines)
    if len(joined) > _ROLLING_SUMMARY_MAX_CHARS:
        joined = joined[-_ROLLING_SUMMARY_MAX_CHARS:].lstrip()
    session.rolling_summary = joined


def detect_meeting_language(texts: list[str]) -> str:
    joined = " ".join(texts)
    if len(_KANA_RE.findall(joined)) >= 3:
        return "ja"
    if len(_HANGUL_RE.findall(joined)) >= 3:
        return "ko"
    cjk_count = len(_CJK_RE.findall(joined))
    ascii_letters = len(_ASCII_LETTER_RE.findall(joined))
    if cjk_count >= 4 and (cjk_count * 3 >= ascii_letters or cjk_count >= 8):
        return "zh"
    return "en"


def resolve_board_language(cfg: AgentConfig, texts: list[str]) -> str:
    if cfg.board_language in ("zh", "en", "ja", "ko"):
        return cfg.board_language
    return detect_meeting_language(texts)


def _lang_hint(lang: str) -> str:
    if lang == "zh":
        return (
            "【语言与术语硬性要求】本场会议为中文会议。所有标题、HMW、议程、暂存区、图形节点、对比项、坐标轴、箭头标签、决议、待办和时间（如「本周四」「下周一」）必须使用简体中文；"
            "仅原样保留发言人原文提到的英文缩写/专有名词（如 Qwen3.5、CPU int8、ASR、VAD、LoRA、6GB、JSON、thinking），严禁把中文翻译成英文。"
            "请输出紧凑合法 JSON（不要多余缩进与空行）。"
        )
    if lang == "ja":
        return (
            "【言語要件】この会議は日本語です。タイトル・HMW・アジェンダ・図形ノード・比較項目・軸ラベル・矢印ラベル・決定事項・アクション項目はすべて簡潔な日本語で記述し、"
            "発言者の固有名詞や専門用語はそのまま保持してください。コンパクトで正しいJSONのみ出力してください。"
        )
    if lang == "ko":
        return (
            "언어 요구사항: 모든 제목, HMW, 의제, 노드, 비교 항목, 결정 사항, 실행 항목을 간결한 한국어로 작성하고 고유명사/전문용어는 원문 그대로 유지하세요. "
            "불필요한 들여쓰기 없이 유효한 단일 JSON만 출력하세요."
        )
    return (
        "Language requirement: Write ALL board text in concise English, keeping the speakers' original terminology, acronyms, and names verbatim. Do not translate. "
        "Output compact valid JSON without extra indentation."
    )


def _clip(text: str, limit: int) -> str:
    t = re.sub(r"\s+", " ", text or "").strip()
    return t if len(t) <= limit else t[: limit - 1].rstrip() + "…"


def _format_user_prompt(
    engine: BoardEngine,
    recent: list[Utterance],
    speaker: str,
    text: str,
    lang: str,
    level: int,
    rolling_summary: str = "",
) -> str:
    if level <= 0:
        board_txt = engine.summary_for_prompt(0)
        rec = recent[-5:]
        rec_cap = 260
        cur_txt = text
        roll = rolling_summary.strip()
    elif level == 1:
        board_txt = engine.summary_for_prompt(1)
        rec = recent[-2:]
        rec_cap = 160
        cur_txt = _clip(text, 800)
        roll = _clip(rolling_summary, 320) if rolling_summary.strip() else ""
    else:
        board_txt = engine.summary_for_prompt(2)
        rec = recent[-1:]
        rec_cap = 100
        cur_txt = _clip(text, 500)
        roll = ""

    recent_lines = "\n".join(f"- {u.speaker}: {_clip(u.text, rec_cap)}" for u in rec) or "(none)"
    roll_block = (
        (f"【更早讨论摘要】\n{roll}\n\n" if lang == "zh" else f"[EARLIER SUMMARY]\n{roll}\n\n")
        if roll
        else ""
    )
    if lang == "zh":
        return (
            f"{_lang_hint(lang)}\n\n"
            f"【当前白板】\n{board_txt}\n\n"
            f"{roll_block}"
            f"【最近上下文】\n{recent_lines}\n\n"
            f"【新发言（做 0~3 个精准增量操作，优先复用已有区块并保留原文术语）】\n"
            f"{speaker}: {cur_txt}\n\n"
            "请只输出合法 JSON："
        )
    return (
        f"{_lang_hint(lang)}\n\n"
        f"[CURRENT WHITEBOARD]\n{board_txt}\n\n"
        f"{roll_block}"
        f"[RECENT CONTEXT]\n{recent_lines}\n\n"
        f"[NEW UTTERANCE — make 0–3 focused incremental ops; append to existing blocks instead of duplicating!]\n"
        f"{speaker}: {cur_txt}\n\n"
        "Output JSON:"
    )


def build_budgeted_user_prompt(
    engine: BoardEngine,
    recent: list[Utterance],
    current: Utterance,
    lang: str,
    cfg: AgentConfig,
    sys_prompt: str,
    rolling_summary: str = "",
    max_output_tokens: int = 1536,
    min_level: int = 0,
) -> tuple[str, int, int]:
    """Select the richest compression level that fits safely inside context_window."""
    ctx_win = max(2048, int(getattr(cfg, "context_window", 8192) or 8192))
    input_budget = max(1200, ctx_win - max_output_tokens - 256)
    sys_tok = estimate_tokens(sys_prompt)

    chosen_prompt = ""
    chosen_level = min_level
    chosen_tok = sys_tok
    for level in range(max(0, min_level), 3):
        prompt = _format_user_prompt(
            engine,
            recent,
            current.speaker,
            current.text,
            lang,
            level=level,
            rolling_summary=rolling_summary,
        )
        total_tok = sys_tok + estimate_tokens(prompt)
        chosen_prompt = prompt
        chosen_level = level
        chosen_tok = total_tok
        if total_tok <= input_budget:
            return prompt, level, total_tok
    return chosen_prompt, chosen_level, chosen_tok


def _build_consolidate_prompt(
    session: Session,
    lang: str,
    level: int,
) -> str:
    if level <= 0:
        n_turns, cap = 20, 220
    elif level == 1:
        n_turns, cap = 12, 150
    else:
        n_turns, cap = 6, 120
    recent_transcript = "\n".join(f"- {u.speaker}: {_clip(u.text, cap)}" for u in session.transcript[-n_turns:])
    board_txt = session.engine.summary_for_prompt(level)
    if lang == "zh":
        return (
            f"{_lang_hint(lang)}\n\n"
            f"【当前白板】\n{board_txt}\n\n"
            f"【会议原文记录】\n{recent_transcript}\n\n"
            "请重新整理为全中文（保留原文专业术语）、带图形/标记/连线箭头的合法 JSON："
        )
    return (
        f"{_lang_hint(lang)}\n\n"
        f"[CURRENT WHITEBOARD]\n{board_txt}\n\n"
        f"[RECENT MEETING TRANSCRIPT]\n{recent_transcript}\n\n"
        "Consolidate into a crisp, deduplicated visual whiteboard JSON (preserving original terms):"
    )


async def consolidate_session(session: Session) -> dict[str, Any]:
    if not session.transcript and not session.engine.state.blocks:
        return {"ok": True, "skipped": True, "latency_ms": 0}
    texts = [u.text for u in session.transcript[-20:]]
    lang = resolve_board_language(session.config, texts)
    sys_prompt = CONSOLIDATE_PROMPT_ZH if lang == "zh" else CONSOLIDATE_PROMPT
    ctx_win = max(2048, int(getattr(session.config, "context_window", 8192) or 8192))
    max_out = 3072
    input_budget = max(1200, ctx_win - max_out - 256)
    sys_tok = estimate_tokens(sys_prompt)

    user_prompt = ""
    used_level = 0
    for level in (0, 1, 2):
        cand = _build_consolidate_prompt(session, lang, level)
        user_prompt = cand
        used_level = level
        if sys_tok + estimate_tokens(cand) <= input_budget:
            break

    try:
        parsed, raw_reply, latency_ms = await call_llm_json(
            session.config, sys_prompt, user_prompt, max_tokens=max_out
        )
    except ContextOverflowError:
        fallback_prompt = _build_consolidate_prompt(session, lang, 2)
        parsed, raw_reply, latency_ms = await call_llm_json(
            session.config, sys_prompt, fallback_prompt, max_tokens=2048
        )
        used_level = 2

    session.engine.replace_from_consolidated(parsed)
    session.active_turns_since_tidy = 0
    return {
        "ok": True,
        "skipped": False,
        "latency_ms": latency_ms,
        "compression_level": used_level,
        "raw_reply": raw_reply,
    }


async def process_utterance(
    session: Session,
    speaker: str,
    text: str,
    source: str = "text",
) -> TurnTrace:
    clean = text.strip()
    utt = Utterance(id=f"u{len(session.transcript) + 1}", speaker=speaker or "Speaker", text=clean, source=source)  # type: ignore[arg-type]
    recent = list(session.transcript[-5:])
    session.transcript.append(utt)
    _update_rolling_summary(session)

    phase_before = session.engine.state.header.phase
    if is_backchannel(clean):
        trace = TurnTrace(
            utterance=utt,
            model=session.config.model,
            provider=session.config.provider,
            latency_ms=0,
            phase_before=phase_before,
            phase_after=phase_before,
            ops=[],
            applied_notes=["Skipped backchannel"],
            skipped_reason="backchannel",
        )
        session.traces.append(trace)
        return trace

    lang = resolve_board_language(session.config, [u.text for u in session.transcript[-10:]])
    configured_prompt = session.config.system_prompt.strip()
    if not configured_prompt or configured_prompt in _BUILTIN_DEFAULT_PROMPTS:
        sys_prompt = DEFAULT_SYSTEM_PROMPT_ZH if lang == "zh" else DEFAULT_SYSTEM_PROMPT
    else:
        sys_prompt = configured_prompt

    chunks = split_long_utterance(clean, max_chars=_MAX_UTTERANCE_CHUNK_CHARS)
    all_ops: list[dict[str, Any]] = []
    all_notes: list[str] = []
    total_latency_ms = 0
    last_raw = ""
    if len(chunks) > 1:
        all_notes.append(f"超长发言已分片处理（{len(chunks)} 段）")

    try:
        for idx, chunk_text in enumerate(chunks):
            chunk_utt = (
                utt
                if len(chunks) == 1
                else Utterance(id=f"{utt.id}c{idx + 1}", speaker=utt.speaker, text=chunk_text, source=utt.source)
            )
            user_prompt, comp_level, est_tok = build_budgeted_user_prompt(
                session.engine,
                recent,
                chunk_utt,
                lang,
                session.config,
                sys_prompt,
                rolling_summary=session.rolling_summary,
                max_output_tokens=1536,
                min_level=0,
            )
            if comp_level > 0:
                all_notes.append(f"上下文自动压缩 Lv{comp_level}（约 {est_tok} tok）")
            try:
                parsed, raw_reply, latency_ms = await call_llm_json(session.config, sys_prompt, user_prompt)
            except ContextOverflowError:
                fb_prompt, _fb_lvl, est2 = build_budgeted_user_prompt(
                    session.engine,
                    recent,
                    chunk_utt,
                    lang,
                    session.config,
                    sys_prompt,
                    rolling_summary="",
                    max_output_tokens=1024,
                    min_level=2,
                )
                parsed, raw_reply, latency_ms = await call_llm_json(
                    session.config, sys_prompt, fb_prompt, max_tokens=1024
                )
                all_notes.append(f"上下文超限自动降级（Lv2，约 {est2} tok）")

            total_latency_ms += latency_ms
            last_raw = raw_reply
            phase_after = parsed.get("phase")
            ops_raw = parsed.get("ops")
            ops: list[dict[str, Any]] = ops_raw if isinstance(ops_raw, list) else []
            session.engine.apply_phase(phase_after)
            notes = session.engine.apply_ops(ops, source_utterance_id=utt.id)
            all_ops.extend(ops)
            all_notes.extend(notes)

        session.active_turns_since_tidy += 1

        # Auto Facilitator Tidy Pass if board grows cluttered or every 6 active turns
        total_items = sum(len(b.items) + len(b.rows) for b in session.engine.state.blocks)
        if session.config.auto_consolidate and (
            len(session.engine.state.blocks) >= 7 or total_items >= 18 or session.active_turns_since_tidy >= 6
        ):
            try:
                tidy_res = await consolidate_session(session)
                all_notes.append(f"自动整理板面（{tidy_res['latency_ms']}ms）")
            except Exception as tidy_err:
                all_notes.append(f"自动整理跳过：{tidy_err}")

        trace = TurnTrace(
            utterance=utt,
            model=session.config.model,
            provider=session.config.provider,
            latency_ms=total_latency_ms,
            phase_before=phase_before,
            phase_after=session.engine.state.header.phase,
            ops=all_ops,
            applied_notes=all_notes or ["No change (restraint)"],
            raw_reply=last_raw,
        )
    except Exception as exc:
        trace = TurnTrace(
            utterance=utt,
            model=session.config.model,
            provider=session.config.provider,
            latency_ms=total_latency_ms,
            phase_before=phase_before,
            phase_after=phase_before,
            ops=all_ops,
            applied_notes=[*all_notes, f"Error: {exc}"],
            error=str(exc),
        )
    session.traces.append(trace)
    return trace


async def rerun_session(session: Session) -> list[TurnTrace]:
    saved = list(session.transcript)
    session.engine = BoardEngine()
    session.transcript = []
    session.traces = []
    session.active_turns_since_tidy = 0
    session.rolling_summary = ""
    session._rolled_count = 0
    for u in saved:
        await process_utterance(session, u.speaker, u.text, source=u.source)
    return session.traces


def create_session() -> Session:
    return Session(id=uuid.uuid4().hex[:8])
