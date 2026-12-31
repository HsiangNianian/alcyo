from __future__ import annotations

from datetime import datetime
from typing import Any, Literal
from pydantic import BaseModel, Field

Phase = Literal["opening", "diverging", "converging", "deciding"]
BlockType = Literal["cluster", "compare", "flow", "diagram", "matrix"]
BlockShape = Literal["auto", "underline", "frame", "callout", "cloud", "brace"]
MarkKind = Literal["", "circle", "underline", "highlight", "strike"]
BoardColor = Literal["ink", "red", "aux"]
EdgeKind = Literal["flow", "vs", "cause", "support"]
ProviderKind = Literal["ollama", "openai"]
BoardLanguage = Literal["auto", "zh", "en"]
Quadrant = Literal["", "tl", "tr", "bl", "br"]
NodeShape = Literal["", "box", "pill", "diamond", "callout"]


class CanvasPos(BaseModel):
    x: float
    y: float


class BoardHeader(BaseModel):
    title: str = "Untitled Meeting"
    hmw: str = ""
    date: str = Field(default_factory=lambda: datetime.now().strftime("%Y-%m-%d"))
    phase: Phase = "opening"


class AgendaItem(BaseModel):
    id: str
    text: str
    done: bool = False


class ParkingItem(BaseModel):
    id: str
    text: str
    source_utterance_id: str | None = None


class BlockItem(BaseModel):
    id: str
    text: str
    color: BoardColor = "ink"
    symbol: str = ""
    votes: int = 0
    starred: bool = False
    quadrant: Quadrant = ""
    node_shape: NodeShape = ""
    mark: MarkKind = ""


class CompareRow(BaseModel):
    left: str
    right: str


class BoardBlock(BaseModel):
    id: str
    block_type: BlockType = "cluster"
    shape: BlockShape = "auto"
    title: str
    color: BoardColor = "ink"
    items: list[BlockItem] = Field(default_factory=list)
    left_header: str = ""
    right_header: str = ""
    rows: list[CompareRow] = Field(default_factory=list)
    x_axis: str = ""
    y_axis: str = ""
    x: float = 36.0
    y: float = 36.0
    source_utterance_id: str | None = None
    created_at: float = 0.0


class BoardEdge(BaseModel):
    id: str
    from_id: str
    to_id: str
    label: str = ""
    kind: EdgeKind = "flow"


class DecisionItem(BaseModel):
    id: str
    text: str
    confirmed: bool = False
    source_utterance_id: str | None = None


class ActionItem(BaseModel):
    id: str
    text: str
    owner: str | None = None
    deadline: str | None = None
    done: bool = False
    confirmed: bool = False
    source_utterance_id: str | None = None


class BoardState(BaseModel):
    header: BoardHeader = Field(default_factory=BoardHeader)
    agenda: list[AgendaItem] = Field(default_factory=list)
    parking: list[ParkingItem] = Field(default_factory=list)
    blocks: list[BoardBlock] = Field(default_factory=list)
    edges: list[BoardEdge] = Field(default_factory=list)
    decisions: list[DecisionItem] = Field(default_factory=list)
    actions: list[ActionItem] = Field(default_factory=list)
    layout: dict[str, CanvasPos] = Field(default_factory=dict)


class Utterance(BaseModel):
    id: str
    speaker: str = "Speaker"
    text: str
    source: Literal["mic", "audio", "text", "replay"] = "text"
    ts: float = Field(default_factory=lambda: datetime.now().timestamp())


class TurnTrace(BaseModel):
    utterance: Utterance
    model: str
    provider: ProviderKind
    latency_ms: int = 0
    phase_before: Phase = "opening"
    phase_after: Phase = "opening"
    ops: list[dict[str, Any]] = Field(default_factory=list)
    applied_notes: list[str] = Field(default_factory=list)
    raw_reply: str = ""
    skipped_reason: str | None = None
    error: str | None = None


class ColorRatio(BaseModel):
    ink: float = 100.0
    red: float = 0.0
    aux: float = 0.0


class QualityReport(BaseModel):
    total_elements: int = 0
    block_count: int = 0
    item_count: int = 0
    color_ratio: ColorRatio = Field(default_factory=ColorRatio)
    avg_label_len: float = 0.0
    verbose_items: list[str] = Field(default_factory=list)
    symbol_count: int = 0
    symbols_used: list[str] = Field(default_factory=list)
    action_completeness: float = 100.0
    decision_confirmed_ratio: float = 100.0
    zones_filled: dict[str, bool] = Field(default_factory=dict)
    zones_score: int = 0
    restraint_ratio: float = 0.0
    warnings: list[str] = Field(default_factory=list)


class AgentConfig(BaseModel):
    provider: ProviderKind = "ollama"
    base_url: str = "http://127.0.0.1:11434"
    model: str = "qwen3.5:4b"
    think: bool = False
    temperature: float = 0.15
    system_prompt: str = ""
    asr_language: str = "auto"
    board_language: BoardLanguage = "auto"
    auto_consolidate: bool = True
    context_window: int = 8192
    api_key: str = ""


class SessionView(BaseModel):
    id: str
    scenario_id: str | None = None
    replay_index: int = 0
    board: BoardState
    transcript: list[Utterance]
    traces: list[TurnTrace]
    quality: QualityReport
    config: AgentConfig


class UtteranceRequest(BaseModel):
    speaker: str = "Speaker"
    text: str
    source: Literal["mic", "audio", "text", "replay"] = "text"


class ReplayStepRequest(BaseModel):
    scenario_id: str


class ConfigPatch(BaseModel):
    provider: ProviderKind | None = None
    base_url: str | None = None
    model: str | None = None
    think: bool | None = None
    temperature: float | None = None
    system_prompt: str | None = None
    asr_language: str | None = None
    board_language: BoardLanguage | None = None
    auto_consolidate: bool | None = None
    context_window: int | None = None
    api_key: str | None = None


class BoardPatch(BaseModel):
    action: Literal[
        "move_block",
        "move_node",
        "toggle_agenda",
        "toggle_action",
        "confirm_decision",
        "confirm_action",
        "vote_item",
        "star_item",
        "mark_item",
        "relayout",
        "edit_block_title",
        "edit_header",
        "delete_block",
        "delete_item",
        "delete_agenda",
        "delete_parking",
        "delete_decision",
        "delete_action",
    ]
    id: str = ""
    block_id: str = ""
    x: float | None = None
    y: float | None = None
    text: str | None = None
    title: str | None = None
    hmw: str | None = None
    mark: MarkKind | None = None
    delta: int = 1
