from __future__ import annotations

import re
import time
from typing import Any

from .models import (
    ActionItem,
    AgendaItem,
    BlockItem,
    BoardBlock,
    BoardEdge,
    BoardPatch,
    BoardState,
    CanvasPos,
    ColorRatio,
    CompareRow,
    DecisionItem,
    ParkingItem,
    QualityReport,
    TurnTrace,
)

STANDARD_SYMBOLS = ("→", "⇒", "↑", "↓", "VS", "⚡", "★", "!", "？", "?", "□", "✓")
SPECIAL_NODE_IDS = ("hmw", "agenda", "parking", "decisions", "actions")
VALID_BLOCK_TYPES = ("cluster", "compare", "flow", "diagram", "matrix")
VALID_BLOCK_SHAPES = ("auto", "underline", "frame", "callout", "cloud", "brace")
VALID_MARKS = ("circle", "underline", "highlight", "strike")
VALID_EDGE_KINDS = ("flow", "vs", "cause", "support")
VALID_QUADRANTS = ("tl", "tr", "bl", "br")
VALID_NODE_SHAPES = ("box", "pill", "diamond", "callout")


def _norm(text: str) -> str:
    return re.sub(r"[\s，。,.！？!?:：;；、\"'“”‘’()（）\[\]【】]", "", text).lower()


def _char_similarity(a: str, b: str) -> float:
    na, nb = _norm(a), _norm(b)
    if not na or not nb:
        return 0.0
    if na == nb:
        return 1.0
    if len(na) >= 4 and len(nb) >= 4 and (na in nb or nb in na):
        return 0.85
    sa, sb = set(na), set(nb)
    return len(sa & sb) / len(sa | sb) if (sa or sb) else 0.0


def _is_cjk_board(state: BoardState) -> bool:
    blob = " ".join(
        [state.header.title, state.header.hmw]
        + [a.text for a in state.agenda]
        + [b.title for b in state.blocks]
        + [d.text for d in state.decisions]
    )
    return len(re.findall(r"[\u4e00-\u9fff]", blob)) >= 2


def _clean_text(text: str, limit: int = 96) -> str:
    s = re.sub(r"\s+", " ", text).strip()
    if len(s) <= limit:
        return s
    cut = limit - 1
    # Never slice an ASCII word in half (e.g. "Drawing Pipeline" -> "Drawing Pi")
    if cut > 0 and cut < len(s) and s[cut - 1].isascii() and s[cut - 1].isalnum() and s[cut].isascii() and s[cut].isalnum():
        lo = max(1, cut - 18)
        for idx in range(cut, lo - 1, -1):
            if s[idx - 1] in " ,;:—-/|·、，；：":
                cut = idx - 1
                break
    return s[:cut].rstrip(" ,;:-/|") + "…"


def _clean_title(title: str) -> str:
    s = re.sub(r"\s+", " ", title).strip()
    s = re.split(r"\s*[|｜]\s*(?:HMW|hmw|核心问题)\s*[:：]?", s, maxsplit=1)[0].strip()
    return _clean_text(s, 100)


def _clean_owner(owner: str | None) -> str | None:
    s = str(owner or "").strip().lstrip("@＠").strip()
    return _clean_text(s, 32) or None


def _safe_color(raw: Any, default: str = "ink") -> str:
    return raw if raw in ("ink", "red", "aux") else default


def _safe_quadrant(raw: Any) -> str:
    q = str(raw or "").strip().lower()
    return q if q in VALID_QUADRANTS else ""


def _safe_node_shape(raw: Any) -> str:
    s = str(raw or "").strip().lower()
    return s if s in VALID_NODE_SHAPES else ""


def _safe_block_shape(raw: Any) -> str:
    s = str(raw or "").strip().lower()
    return s if s in VALID_BLOCK_SHAPES else "auto"


def _safe_mark(raw: Any) -> str:
    s = str(raw or "").strip().lower()
    return s if s in VALID_MARKS else ""


_STRIKE_HINTS = ("放弃", "排除", "淘汰", "废弃", "不要用", "弃用", "rejected", "drop ", "avoid ")
_HIGHLIGHT_HINTS = ("胜出", "实测稳", "推荐", "采用", "最佳", "首选", "winner", "chosen", "best")


def _infer_mark(text: str, color: str, symbol: str, starred: bool, block_type: str = "") -> str:
    t = text.lower()
    if any(h in t for h in _STRIKE_HINTS):
        return "strike"
    if starred or symbol == "★" or any(h in t for h in _HIGHLIGHT_HINTS):
        return "highlight"
    if color == "red" or symbol == "!":
        return "circle" if len(text) <= 14 else "underline"
    if block_type == "cluster" and any(ch in text for ch in ("→", "⇒", "↑", "↓")):
        return "underline"
    return ""


def _vis_em(text: str) -> float:
    return sum(1.75 if ord(ch) > 127 else 0.92 for ch in text)


def _est_lines(text: str, width_em: float) -> int:
    if not text.strip():
        return 1
    return max(1, int((_vis_em(text) + width_em - 0.01) // width_em))


def _block_est_size(b: BoardBlock) -> tuple[float, float]:
    if b.block_type == "flow":
        if not b.items:
            return 380.0, 124.0
        row_w = sum(max(132.0, min(226.0, _vis_em(it.text) * 11.2 + 54.0)) for it in b.items)
        row_w += max(0, len(b.items) - 1) * 34.0 + 36.0
        w = max(420.0, min(1020.0, row_w))
        h = 136.0 if len(b.items) <= 6 else 214.0
        return w, h
    if b.block_type == "diagram":
        return 500.0, 296.0
    if b.block_type == "matrix":
        return 404.0, 292.0
    if b.block_type == "compare":
        rows_h = sum(16.0 + max(_est_lines(r.left, 15.0), _est_lines(r.right, 15.0)) * 26.0 for r in b.rows)
        return 430.0, max(148.0, 104.0 + rows_h)
    items_h = sum(10.0 + _est_lines(it.text, 24.0) * 23.0 for it in b.items)
    return 316.0, max(108.0, 66.0 + items_h)


def _special_est_size(state: BoardState, nid: str) -> tuple[float, float]:
    if nid == "hmw":
        lines = _est_lines(state.header.hmw, 42.0)
        return min(640.0, max(360.0, _vis_em(state.header.hmw) * 14.0 + 48.0)), 52.0 + lines * 32.0
    if nid == "agenda":
        h = 54.0 + sum(14.0 + _est_lines(a.text, 18.0) * 24.0 for a in state.agenda)
        return 260.0, max(88.0, h)
    if nid == "parking":
        h = 74.0 + sum(12.0 + _est_lines(p.text, 16.0) * 24.0 for p in state.parking)
        return 262.0, max(112.0, h)
    if nid == "decisions":
        h = 56.0 + sum(14.0 + _est_lines(d.text, 19.0) * 25.0 for d in state.decisions)
        return 288.0, max(92.0, h)
    if nid == "actions":
        h = 58.0 + sum(34.0 + _est_lines(a.text, 20.0) * 24.0 for a in state.actions)
        return 318.0, max(108.0, h)
    return 260.0, 120.0


def _block_est_height(b: BoardBlock) -> float:
    return _block_est_size(b)[1]


class BoardEngine:
    def __init__(self, state: BoardState | None = None) -> None:
        self.state = state if state is not None else BoardState()
        self._counters = {"a": 0, "p": 0, "b": 0, "i": 0, "e": 0, "d": 0, "t": 0}
        self._user_moved: set[str] = set()
        self._sync_counters()

    def _sync_counters(self) -> None:
        def max_num(items: list[Any], prefix: str) -> int:
            best = 0
            for item in items:
                m = re.match(rf"^{prefix}(\d+)$", getattr(item, "id", ""))
                if m:
                    best = max(best, int(m.group(1)))
            return best

        self._counters["a"] = max_num(self.state.agenda, "a")
        self._counters["p"] = max_num(self.state.parking, "p")
        self._counters["b"] = max_num(self.state.blocks, "b")
        self._counters["e"] = max_num(self.state.edges, "e")
        self._counters["d"] = max_num(self.state.decisions, "d")
        self._counters["t"] = max_num(self.state.actions, "t")
        best_i = 0
        for b in self.state.blocks:
            best_i = max(best_i, max_num(b.items, "i"))
        self._counters["i"] = best_i

    def _next_id(self, prefix: str) -> str:
        self._counters[prefix] += 1
        return f"{prefix}{self._counters[prefix]}"

    def _node_is_present(self, nid: str) -> bool:
        if nid == "hmw":
            return bool(self.state.header.hmw)
        if nid == "agenda":
            return bool(self.state.agenda)
        if nid == "parking":
            return bool(self.state.parking)
        if nid == "decisions":
            return bool(self.state.decisions)
        if nid == "actions":
            return bool(self.state.actions)
        return self._find_block(nid) is not None

    def _valid_node_id(self, nid: str) -> bool:
        return nid in SPECIAL_NODE_IDS or self._find_block(nid) is not None

    def _ensure_special_pos(self, nid: str) -> None:
        if nid in self.state.layout:
            return
        has_left = bool(self.state.agenda or self.state.parking)
        center_x = 316.0 if has_left else 56.0
        if nid == "hmw":
            self.state.layout["hmw"] = CanvasPos(x=center_x + 48.0, y=24.0)
        elif nid == "agenda":
            self.state.layout["agenda"] = CanvasPos(x=24.0, y=32.0)
        elif nid == "parking":
            ag_h = 74.0 + len(self.state.agenda) * 34.0 if self.state.agenda else 0.0
            self.state.layout["parking"] = CanvasPos(x=24.0, y=(32.0 + ag_h + 38.0) if ag_h else 32.0)
        elif nid == "decisions":
            right_x = self._calc_right_x(center_x)
            top_y = 136.0 if self.state.header.hmw else 32.0
            self.state.layout["decisions"] = CanvasPos(x=right_x, y=top_y)
        elif nid == "actions":
            right_x = self._calc_right_x(center_x)
            top_y = 136.0 if self.state.header.hmw else 32.0
            dec_h = (82.0 + len(self.state.decisions) * 44.0) if self.state.decisions else 0.0
            self.state.layout["actions"] = CanvasPos(x=right_x, y=top_y + (dec_h + 38.0 if dec_h else 0.0))

    def _calc_right_x(self, center_x: float) -> float:
        max_r = center_x + 760.0
        for b in self.state.blocks:
            bw, _ = _block_est_size(b)
            max_r = max(max_r, b.x + bw)
        return max_r + 64.0

    def resolve_overlaps(self) -> None:
        """Deterministically eliminate ANY bounding-box overlaps during live drawing (zero LLM needed)."""
        s = self.state
        pad_x = 68.0
        pad_y = 52.0

        # 1. Keep HMW strictly above center blocks
        if s.header.hmw:
            self._ensure_special_pos("hmw")
            _, hmw_h = _special_est_size(s, "hmw")
            min_top = s.layout["hmw"].y + hmw_h + 46.0
            for b in s.blocks:
                if b.id not in self._user_moved and b.y < min_top:
                    b.y = min_top

        # 2. Keep parking below agenda on the left rail
        if s.agenda and s.parking and "parking" not in self._user_moved:
            self._ensure_special_pos("agenda")
            self._ensure_special_pos("parking")
            _, ag_h = _special_est_size(s, "agenda")
            need_y = s.layout["agenda"].y + ag_h + 44.0
            if s.layout["parking"].y < need_y:
                s.layout["parking"].y = need_y

        # 3. Pairwise AABB separation across center blocks
        ordered = sorted(s.blocks, key=lambda b: (b.y, b.x))
        for _ in range(10):
            changed = False
            for i in range(len(ordered)):
                a = ordered[i]
                aw, ah = _block_est_size(a)
                for j in range(i + 1, len(ordered)):
                    b = ordered[j]
                    bw, bh = _block_est_size(b)
                    # Check overlap including generous breathing room
                    ov_x = min(a.x + aw + pad_x, b.x + bw + pad_x) - max(a.x, b.x)
                    ov_y = min(a.y + ah + pad_y, b.y + bh + pad_y) - max(a.y, b.y)
                    if ov_x <= 0 or ov_y <= 0:
                        continue
                    # Move the non-pinned block; prefer moving lower one if either is pinned
                    mover, fixed, fw, fh = (b, a, aw, ah)
                    if b.id in self._user_moved and a.id not in self._user_moved:
                        mover, fixed, fw, fh = (a, b, bw, bh)
                    elif b.id in self._user_moved and a.id in self._user_moved:
                        continue
                    mw, _ = _block_est_size(mover)
                    raw_ov_x = min(fixed.x + fw, mover.x + mw) - max(fixed.x, mover.x)
                    narrow = max(1.0, min(fw, mw))
                    if raw_ov_x > narrow * 0.38 or fixed.block_type == "flow" or mover.block_type == "flow":
                        new_y = round(fixed.y + fh + pad_y)
                        if mover.y < new_y:
                            mover.y = new_y
                            changed = True
                    else:
                        new_x = round(fixed.x + fw + pad_x + 8.0)
                        if mover.x < new_x:
                            mover.x = new_x
                            changed = True
            if not changed:
                break

        # 4. Keep right-side decisions/actions strictly right of all center blocks
        if s.blocks:
            max_r = max(b.x + _block_est_size(b)[0] for b in s.blocks)
            min_right_x = round(max_r + 76.0)
            if s.decisions and "decisions" not in self._user_moved:
                self._ensure_special_pos("decisions")
                if s.layout["decisions"].x < min_right_x:
                    s.layout["decisions"].x = min_right_x
            if s.actions and "actions" not in self._user_moved:
                self._ensure_special_pos("actions")
                if s.layout["actions"].x < min_right_x:
                    s.layout["actions"].x = min_right_x
        if s.decisions and s.actions and "actions" not in self._user_moved:
            _, dec_h = _special_est_size(s, "decisions")
            need_ay = round(s.layout["decisions"].y + dec_h + 44.0)
            if s.layout["actions"].y < need_ay:
                s.layout["actions"].y = need_ay

    def relayout_canvas(self) -> None:
        """Open unified spatial layout across the whole whiteboard (no overlap, generous arrow gutters)."""
        self._user_moved.clear()
        s = self.state
        has_left = bool(s.agenda or s.parking)
        left_x = 28.0
        center_x = 316.0 if has_left else 56.0
        top_y = 140.0 if s.header.hmw else 32.0
        gap_y = 58.0
        gutter_x = 96.0

        if s.agenda:
            s.layout["agenda"] = CanvasPos(x=left_x, y=32.0)
        if s.parking:
            ag_h = 74.0 + len(s.agenda) * 34.0 if s.agenda else 0.0
            s.layout["parking"] = CanvasPos(x=left_x, y=(32.0 + ag_h + 44.0) if ag_h else 32.0)

        # Two-pass column placement so col1 sits strictly right of widest col0 block + arrow gutter
        col_blocks: list[list[BoardBlock]] = [[], []]
        wide_flows: list[BoardBlock] = []
        col_est_h = [top_y, top_y]
        for b in s.blocks:
            bw, bh = _block_est_size(b)
            if b.block_type == "flow" and len(b.items) >= 3:
                wide_flows.append(b)
            else:
                c = 0 if col_est_h[0] <= col_est_h[1] else 1
                col_blocks[c].append(b)
                col_est_h[c] += bh + gap_y

        cur_y = top_y
        max_block_right = center_x + 760.0 if s.blocks else center_x + 560.0
        for b in wide_flows:
            bw, bh = _block_est_size(b)
            b.x = center_x
            b.y = cur_y
            max_block_right = max(max_block_right, b.x + bw)
            cur_y += bh + gap_y + 12.0

        col0_max_w = max((_block_est_size(b)[0] for b in col_blocks[0]), default=320.0)
        col_x = [center_x, round(center_x + col0_max_w + gutter_x)]
        col_y = [cur_y, cur_y]
        for c in (0, 1):
            for b in col_blocks[c]:
                bw, bh = _block_est_size(b)
                b.x = col_x[c]
                b.y = col_y[c]
                max_block_right = max(max_block_right, b.x + bw)
                col_y[c] += bh + gap_y

        if s.header.hmw:
            span = max(580.0, max_block_right - center_x)
            hmw_w = min(640.0, max(440.0, span * 0.72))
            s.layout["hmw"] = CanvasPos(x=round(center_x + (span - hmw_w) / 2.0), y=20.0)

        right_x = round(max_block_right + 76.0)
        if s.decisions:
            s.layout["decisions"] = CanvasPos(x=right_x, y=top_y)
        if s.actions:
            _, dec_h = _special_est_size(s, "decisions")
            s.layout["actions"] = CanvasPos(x=right_x, y=top_y + ((dec_h + 44.0) if s.decisions else 0.0))
        self.resolve_overlaps()

    def relayout_blocks(self) -> None:
        self.relayout_canvas()

    def _place_new_block(self, b: BoardBlock) -> tuple[float, float]:
        has_left = bool(self.state.agenda or self.state.parking)
        center_x = 316.0 if has_left else 56.0
        top_y = 136.0 if self.state.header.hmw else 32.0
        col_x = [center_x, center_x + 440.0]
        col_y = [top_y, top_y]
        gap_y = 44.0
        for ex in self.state.blocks:
            ew, eh = _block_est_size(ex)
            if ex.block_type == "flow" and len(ex.items) >= 3:
                ny = ex.y + eh + gap_y
                col_y[0] = max(col_y[0], ny)
                col_y[1] = max(col_y[1], ny)
            else:
                col = 0 if abs(ex.x - col_x[0]) < abs(ex.x - col_x[1]) else 1
                col_y[col] = max(col_y[col], ex.y + eh + gap_y)
        if b.block_type == "flow" and len(b.items) >= 3:
            return center_x + 40.0, max(col_y[0], col_y[1])
        col = 0 if col_y[0] <= col_y[1] else 1
        return col_x[col], col_y[col]

    def _find_block(self, bid: str) -> BoardBlock | None:
        return next((b for b in self.state.blocks if b.id == bid), None)

    def _find_similar_block(self, title: str) -> BoardBlock | None:
        best: BoardBlock | None = None
        best_sc = 0.0
        for b in self.state.blocks:
            sc = _char_similarity(b.title, title)
            if sc > best_sc:
                best_sc = sc
                best = b
        return best if best_sc >= 0.72 else None

    def _ensure_meaningful_edges(self) -> None:
        """If the LLM didn't emit any edges, synthesize a clean minimal spine so diagrams read connected."""
        if self.state.edges or not self.state.blocks:
            return
        blocks = self.state.blocks
        is_zh = _is_cjk_board(self.state)
        # HMW -> first block
        if self.state.header.hmw:
            self.state.edges.append(
                BoardEdge(id=self._next_id("e"), from_id="hmw", to_id=blocks[0].id, kind="flow", label="拆解" if is_zh else "Explore")
            )
        # Connect up to 2 progressive links across main blocks
        for i in range(min(2, len(blocks) - 1)):
            cur, nxt = blocks[i], blocks[i + 1]
            kind = "vs" if nxt.block_type == "compare" else ("cause" if nxt.color == "red" else "flow")
            label = "VS" if kind == "vs" else (("瓶颈" if is_zh else "Blocker") if kind == "cause" else "")
            self.state.edges.append(
                BoardEdge(id=self._next_id("e"), from_id=cur.id, to_id=nxt.id, kind=kind, label=label)  # type: ignore[arg-type]
            )
        # Connect final block -> decisions -> actions
        if self.state.decisions:
            anchor = next((b for b in reversed(blocks) if b.block_type in ("compare", "matrix", "diagram")), blocks[-1])
            self.state.edges.append(
                BoardEdge(id=self._next_id("e"), from_id=anchor.id, to_id="decisions", kind="flow", label="结论" if is_zh else "Decision")
            )
            if self.state.actions:
                self.state.edges.append(
                    BoardEdge(id=self._next_id("e"), from_id="decisions", to_id="actions", kind="support", label="落地" if is_zh else "Action")
                )
        elif self.state.actions:
            self.state.edges.append(
                BoardEdge(id=self._next_id("e"), from_id=blocks[-1].id, to_id="actions", kind="flow", label="落地" if is_zh else "Action")
            )

    def apply_phase(self, phase: str | None) -> None:
        if phase in ("opening", "diverging", "converging", "deciding"):
            self.state.header.phase = phase  # type: ignore[assignment]

    def apply_ops(self, ops: list[dict[str, Any]], source_utterance_id: str | None = None) -> list[str]:
        notes: list[str] = []
        for raw in ops:
            if not isinstance(raw, dict):
                continue
            op = str(raw.get("op", "")).strip()

            if op == "set_header":
                title = _clean_title(str(raw.get("title", "")))
                hmw = _clean_text(str(raw.get("hmw", "")), 140)
                if title:
                    self.state.header.title = title
                if hmw:
                    self.state.header.hmw = hmw
                    self._ensure_special_pos("hmw")
                notes.append(f"更新标题：{self.state.header.title}")

            elif op == "add_agenda":
                text = _clean_text(str(raw.get("text", "")), 72)
                if text and not any(_char_similarity(a.text, text) >= 0.78 for a in self.state.agenda):
                    aid = self._next_id("a")
                    self.state.agenda.append(AgendaItem(id=aid, text=text, done=False))
                    self._ensure_special_pos("agenda")
                    notes.append(f"新增议程 {aid}：{text}")

            elif op == "toggle_agenda":
                aid = str(raw.get("id", "")).strip()
                done = bool(raw.get("done", True))
                target = next((a for a in self.state.agenda if a.id == aid), None)
                if target is None and raw.get("text"):
                    t = str(raw["text"])
                    target = max(self.state.agenda, key=lambda a: _char_similarity(a.text, t), default=None)
                if target:
                    target.done = done
                    notes.append(f"{'✓' if done else '□'} 议程 {target.id}")

            elif op == "add_parking":
                text = _clean_text(str(raw.get("text", "")).lstrip("？? "), 84)
                if text and not any(_char_similarity(p.text, text) >= 0.78 for p in self.state.parking):
                    pid = self._next_id("p")
                    self.state.parking.append(ParkingItem(id=pid, text=text, source_utterance_id=source_utterance_id))
                    self._ensure_special_pos("parking")
                    notes.append(f"暂存 {pid}：{text}")

            elif op == "add_block":
                title = _clean_text(str(raw.get("title", "")), 56)
                btype = str(raw.get("block_type", "cluster"))
                if btype not in VALID_BLOCK_TYPES:
                    btype = "cluster"
                if not title:
                    continue
                existing = self._find_similar_block(title)
                if existing is not None:
                    raw_items = raw.get("items") or []
                    if isinstance(raw_items, list):
                        for ri in raw_items:
                            it_text = ri.get("text", "") if isinstance(ri, dict) else str(ri)
                            self._add_item_to_block(existing, it_text, ri if isinstance(ri, dict) else {})
                    raw_rows = raw.get("rows") or []
                    if existing.block_type == "compare" and isinstance(raw_rows, list):
                        for rr in raw_rows:
                            if isinstance(rr, dict):
                                left, right = _clean_text(str(rr.get("left", "")), 64), _clean_text(str(rr.get("right", "")), 64)
                                if left or right:
                                    existing.rows.append(CompareRow(left=left, right=right))
                    notes.append(f"归并进已有区块 {existing.id}（{existing.title}）")
                    continue

                b = BoardBlock(
                    id=self._next_id("b"),
                    block_type=btype,  # type: ignore[arg-type]
                    shape=_safe_block_shape(raw.get("shape")),  # type: ignore[arg-type]
                    title=title,
                    color=_safe_color(raw.get("color")),  # type: ignore[arg-type]
                    left_header=_clean_text(str(raw.get("left_header", "")), 44),
                    right_header=_clean_text(str(raw.get("right_header", "")), 44),
                    x_axis=_clean_text(str(raw.get("x_axis", "")), 36),
                    y_axis=_clean_text(str(raw.get("y_axis", "")), 36),
                    source_utterance_id=source_utterance_id,
                    created_at=time.time(),
                )
                for ri in (raw.get("items") or []):
                    it_text = ri.get("text", "") if isinstance(ri, dict) else str(ri)
                    self._add_item_to_block(b, it_text, ri if isinstance(ri, dict) else {})
                for rr in (raw.get("rows") or []):
                    if isinstance(rr, dict):
                        left, right = _clean_text(str(rr.get("left", "")), 64), _clean_text(str(rr.get("right", "")), 64)
                        if left or right:
                            b.rows.append(CompareRow(left=left, right=right))
                bx, by = self._place_new_block(b)
                b.x, b.y = bx, by
                self.state.blocks.append(b)
                notes.append(f"新增{btype}区块 {b.id}：{b.title}")

            elif op == "add_item":
                bid = str(raw.get("block_id", "")).strip()
                target = self._find_block(bid)
                if target is None and raw.get("block_title"):
                    target = self._find_similar_block(str(raw["block_title"]))
                if target is None and self.state.blocks:
                    target = self.state.blocks[-1]
                if target is None:
                    fallback_title = "重点笔记" if _is_cjk_board(self.state) else "Key Notes"
                    bx, by = self._place_new_block(BoardBlock(id="tmp", title=fallback_title))
                    target = BoardBlock(id=self._next_id("b"), block_type="cluster", title=fallback_title, x=bx, y=by)
                    self.state.blocks.append(target)
                note = self._add_item_to_block(target, str(raw.get("text", "")), raw)
                if note:
                    notes.append(note)

            elif op == "add_compare_row":
                bid = str(raw.get("block_id", "")).strip()
                target = self._find_block(bid)
                if target is None:
                    target = next((b for b in self.state.blocks if b.block_type == "compare"), None)
                if target and target.block_type == "compare":
                    left = _clean_text(str(raw.get("left", "")), 64)
                    right = _clean_text(str(raw.get("right", "")), 64)
                    if left or right:
                        target.rows.append(CompareRow(left=left, right=right))
                        notes.append(f"对比行 {target.id}：{left} VS {right}")

            elif op == "vote_item":
                bid = str(raw.get("block_id", "")).strip()
                iid = str(raw.get("item_id", "")).strip()
                delta = int(raw.get("delta", 1) or 1)
                found = self._find_item(bid, iid)
                if found:
                    b, it = found
                    it.votes = max(0, it.votes + delta)
                    notes.append(f"投票 {b.id}.{it.id}（{it.votes} 票）")

            elif op == "star_item":
                bid = str(raw.get("block_id", "")).strip()
                iid = str(raw.get("item_id", "")).strip()
                starred = bool(raw.get("starred", True))
                found = self._find_item(bid, iid)
                if found:
                    b, it = found
                    it.starred = starred
                    if starred and not it.symbol:
                        it.symbol = "★"
                    notes.append(f"标星 {b.id}.{it.id}")

            elif op == "add_edge":
                from_id = str(raw.get("from_id", "")).strip()
                to_id = str(raw.get("to_id", "")).strip()
                if (
                    from_id
                    and to_id
                    and from_id != to_id
                    and self._valid_node_id(from_id)
                    and self._valid_node_id(to_id)
                ):
                    if not any(e.from_id == from_id and e.to_id == to_id for e in self.state.edges):
                        kind = str(raw.get("kind", "flow"))
                        if kind not in VALID_EDGE_KINDS:
                            kind = "flow"
                        label = _clean_text(str(raw.get("label", "") or ("VS" if kind == "vs" else "")), 16)
                        self.state.edges.append(
                            BoardEdge(id=self._next_id("e"), from_id=from_id, to_id=to_id, kind=kind, label=label)  # type: ignore[arg-type]
                        )
                        notes.append(f"连线 {from_id} -[{kind}]-> {to_id}")

            elif op == "add_decision":
                text = _clean_text(str(raw.get("text", "")), 100)
                if text and not any(_char_similarity(d.text, text) >= 0.78 for d in self.state.decisions):
                    did = self._next_id("d")
                    self.state.decisions.append(DecisionItem(id=did, text=text, confirmed=False, source_utterance_id=source_utterance_id))
                    self._ensure_special_pos("decisions")
                    notes.append(f"新增决议 {did}：{text}")

            elif op == "add_action":
                text = _clean_text(str(raw.get("text", "")), 100)
                if text and not any(_char_similarity(a.text, text) >= 0.78 for a in self.state.actions):
                    owner = _clean_owner(raw.get("owner"))
                    deadline = _clean_text(str(raw.get("deadline", "") or ""), 32) or None
                    tid = self._next_id("t")
                    self.state.actions.append(
                        ActionItem(id=tid, text=text, owner=owner, deadline=deadline, source_utterance_id=source_utterance_id)
                    )
                    self._ensure_special_pos("actions")
                    notes.append(f"新增待办 {tid}：{text}")
        self.resolve_overlaps()
        return notes

    def _add_item_to_block(self, block: BoardBlock, raw_text: str, meta: dict[str, Any]) -> str | None:
        text = _clean_text(str(raw_text), 96)
        if not text:
            return None
        for existing in block.items:
            if _char_similarity(existing.text, text) >= 0.78:
                existing.votes += 1
                return f"合并重复要点 → {block.id}.{existing.id} +1 票"
        color = _safe_color(meta.get("color"))
        sym = str(meta.get("symbol", "") or "").strip()[:2]
        if not sym and color == "red":
            sym = "!"
        mark = _safe_mark(meta.get("mark")) or _infer_mark(text, color, sym, False, block.block_type)
        it = BlockItem(
            id=self._next_id("i"),
            text=text,
            color=color,  # type: ignore[arg-type]
            symbol=sym,
            quadrant=_safe_quadrant(meta.get("quadrant")),  # type: ignore[arg-type]
            node_shape=_safe_node_shape(meta.get("node_shape")),  # type: ignore[arg-type]
            mark=mark,  # type: ignore[arg-type]
        )
        block.items.append(it)
        return f"追加 {block.id}·{it.id}：{text}"

    def _find_item(self, bid: str, iid: str) -> tuple[BoardBlock, BlockItem] | None:
        for b in self.state.blocks:
            if bid and b.id != bid:
                continue
            for it in b.items:
                if it.id == iid:
                    return b, it
        return None

    def replace_from_consolidated(self, data: dict[str, Any]) -> None:
        """Replace board cleanly from a Visual Tidy Pass JSON object, preserving edges."""
        hdr = data.get("header") or {}
        if isinstance(hdr, dict):
            if t := _clean_title(str(hdr.get("title", ""))):
                self.state.header.title = t
            if h := _clean_text(str(hdr.get("hmw", "")), 140):
                self.state.header.hmw = h
            self.apply_phase(hdr.get("phase"))

        if isinstance(data.get("agenda"), list) and data["agenda"]:
            new_ag = []
            for idx, a in enumerate(data["agenda"], 1):
                if isinstance(a, dict) and str(a.get("text", "")).strip():
                    new_ag.append(AgendaItem(id=f"a{idx}", text=_clean_text(str(a["text"]), 72), done=bool(a.get("done", False))))
            if new_ag:
                self.state.agenda = new_ag

        if isinstance(data.get("parking"), list):
            new_pk = []
            for idx, p in enumerate(data["parking"], 1):
                txt = p.get("text", "") if isinstance(p, dict) else str(p)
                txt = _clean_text(str(txt).lstrip("？? "), 84)
                if txt:
                    new_pk.append(ParkingItem(id=f"p{idx}", text=txt))
            self.state.parking = new_pk

        if isinstance(data.get("decisions"), list):
            new_d = []
            for idx, d in enumerate(data["decisions"], 1):
                txt = d.get("text", "") if isinstance(d, dict) else str(d)
                txt = _clean_text(str(txt), 100)
                if txt:
                    new_d.append(
                        DecisionItem(
                            id=f"d{idx}",
                            text=txt,
                            confirmed=bool(d.get("confirmed", False)) if isinstance(d, dict) else False,
                        )
                    )
            self.state.decisions = new_d

        if isinstance(data.get("actions"), list):
            new_t = []
            for idx, a in enumerate(data["actions"], 1):
                if isinstance(a, dict) and str(a.get("text", "")).strip():
                    new_t.append(
                        ActionItem(
                            id=f"t{idx}",
                            text=_clean_text(str(a["text"]), 100),
                            owner=_clean_owner(a.get("owner")),
                            deadline=_clean_text(str(a.get("deadline", "") or ""), 32) or None,
                            done=bool(a.get("done", False)),
                        )
                    )
            self.state.actions = new_t

        id_map: dict[str, str] = {}
        if isinstance(data.get("blocks"), list) and data["blocks"]:
            new_blocks: list[BoardBlock] = []
            item_seq = 0
            for idx, rb in enumerate(data["blocks"], 1):
                if not isinstance(rb, dict):
                    continue
                btype = str(rb.get("block_type", "cluster"))
                if btype not in VALID_BLOCK_TYPES:
                    btype = "cluster"
                title = _clean_text(str(rb.get("title", "")), 56)
                if not title:
                    continue
                raw_id = str(rb.get("id", "")).strip()
                new_id = f"b{idx}"
                if raw_id:
                    id_map[raw_id] = new_id
                id_map[new_id] = new_id
                items: list[BlockItem] = []
                for ri in (rb.get("items") or []):
                    if isinstance(ri, dict):
                        txt = _clean_text(str(ri.get("text", "")), 96)
                        if txt:
                            item_seq += 1
                            col = _safe_color(ri.get("color"))
                            sym = str(ri.get("symbol", "") or "").strip()[:2]
                            starred = bool(ri.get("starred", False))
                            mark = _safe_mark(ri.get("mark")) or _infer_mark(txt, col, sym, starred, btype)
                            items.append(
                                BlockItem(
                                    id=f"i{item_seq}",
                                    text=txt,
                                    color=col,  # type: ignore[arg-type]
                                    symbol=sym,
                                    votes=int(ri.get("votes", 0) or 0),
                                    starred=starred,
                                    quadrant=_safe_quadrant(ri.get("quadrant")),  # type: ignore[arg-type]
                                    node_shape=_safe_node_shape(ri.get("node_shape")),  # type: ignore[arg-type]
                                    mark=mark,  # type: ignore[arg-type]
                                )
                            )
                rows: list[CompareRow] = []
                for rr in (rb.get("rows") or []):
                    if isinstance(rr, dict):
                        l, r = _clean_text(str(rr.get("left", "")), 64), _clean_text(str(rr.get("right", "")), 64)
                        if l or r:
                            rows.append(CompareRow(left=l, right=r))
                new_blocks.append(
                    BoardBlock(
                        id=new_id,
                        block_type=btype,  # type: ignore[arg-type]
                        shape=_safe_block_shape(rb.get("shape")),  # type: ignore[arg-type]
                        title=title,
                        color=_safe_color(rb.get("color")),  # type: ignore[arg-type]
                        items=items,
                        left_header=_clean_text(str(rb.get("left_header", "")), 44),
                        right_header=_clean_text(str(rb.get("right_header", "")), 44),
                        rows=rows,
                        x_axis=_clean_text(str(rb.get("x_axis", "")), 36),
                        y_axis=_clean_text(str(rb.get("y_axis", "")), 36),
                    )
                )
            if new_blocks:
                self.state.blocks = new_blocks

        # Preserve valid edges emitted by the Tidy Pass
        new_edges: list[BoardEdge] = []
        raw_edges = data.get("edges")
        if isinstance(raw_edges, list):
            for idx, re_item in enumerate(raw_edges, 1):
                if not isinstance(re_item, dict):
                    continue
                fid = str(re_item.get("from_id", "")).strip()
                tid = str(re_item.get("to_id", "")).strip()
                fid = id_map.get(fid, fid)
                tid = id_map.get(tid, tid)
                if not fid or not tid or fid == tid:
                    continue
                if not (self._node_is_present(fid) and self._node_is_present(tid)):
                    continue
                if any(e.from_id == fid and e.to_id == tid for e in new_edges):
                    continue
                kind = str(re_item.get("kind", "flow"))
                if kind not in VALID_EDGE_KINDS:
                    kind = "flow"
                label = _clean_text(str(re_item.get("label", "") or ("VS" if kind == "vs" else "")), 16)
                new_edges.append(
                    BoardEdge(id=f"e{idx}", from_id=fid, to_id=tid, kind=kind, label=label)  # type: ignore[arg-type]
                )
        self.state.edges = new_edges
        self._sync_counters()
        self._ensure_meaningful_edges()
        self.relayout_canvas()

    def apply_patch(self, patch: BoardPatch) -> None:
        act = patch.action
        if act in ("move_block", "move_node") and patch.x is not None and patch.y is not None:
            nx, ny = max(0.0, patch.x), max(0.0, patch.y)
            self._user_moved.add(patch.id)
            if patch.id in SPECIAL_NODE_IDS:
                self.state.layout[patch.id] = CanvasPos(x=nx, y=ny)
            elif b := self._find_block(patch.id):
                b.x = nx
                b.y = ny
        elif act == "toggle_agenda":
            if a := next((x for x in self.state.agenda if x.id == patch.id), None):
                a.done = not a.done
        elif act == "toggle_action":
            if t := next((x for x in self.state.actions if x.id == patch.id), None):
                t.done = not t.done
        elif act == "confirm_decision":
            if d := next((x for x in self.state.decisions if x.id == patch.id), None):
                d.confirmed = not d.confirmed
        elif act == "confirm_action":
            if t := next((x for x in self.state.actions if x.id == patch.id), None):
                t.confirmed = not t.confirmed
        elif act == "vote_item":
            if found := self._find_item(patch.block_id, patch.id):
                found[1].votes = max(0, found[1].votes + patch.delta)
        elif act == "star_item":
            if found := self._find_item(patch.block_id, patch.id):
                found[1].starred = not found[1].starred
        elif act == "mark_item":
            if found := self._find_item(patch.block_id, patch.id):
                found[1].mark = _safe_mark(patch.mark)  # type: ignore[assignment]
        elif act == "relayout":
            self.relayout_canvas()
        elif act == "edit_block_title" and patch.text is not None:
            if b := self._find_block(patch.id):
                b.title = patch.text.strip() or b.title
        elif act == "edit_header":
            if patch.title is not None:
                self.state.header.title = patch.title.strip()
            if patch.hmw is not None:
                self.state.header.hmw = patch.hmw.strip()
                if self.state.header.hmw:
                    self._ensure_special_pos("hmw")
        elif act == "delete_block":
            self.state.blocks = [b for b in self.state.blocks if b.id != patch.id]
            self.state.edges = [e for e in self.state.edges if e.from_id != patch.id and e.to_id != patch.id]
        elif act == "delete_item":
            for b in self.state.blocks:
                if not patch.block_id or b.id == patch.block_id:
                    b.items = [it for it in b.items if it.id != patch.id]
        elif act == "delete_agenda":
            self.state.agenda = [a for a in self.state.agenda if a.id != patch.id]
        elif act == "delete_parking":
            self.state.parking = [p for p in self.state.parking if p.id != patch.id]
        elif act == "delete_decision":
            self.state.decisions = [d for d in self.state.decisions if d.id != patch.id]
        elif act == "delete_action":
            self.state.actions = [t for t in self.state.actions if t.id != patch.id]

    def summary_for_prompt(self, level: int = 0) -> str:
        s = self.state

        def _cap(txt: str, n: int) -> str:
            t = re.sub(r"\s+", " ", txt or "").strip()
            return t if len(t) <= n else t[: n - 1].rstrip() + "…"

        if level <= 0:
            lines = [
                f"Phase: {s.header.phase}",
                f"Header: {s.header.title} | HMW: {s.header.hmw or '(unset)'}",
            ]
            if s.agenda:
                lines.append("Agenda: " + " ; ".join(f"{a.id}[{'✓' if a.done else '□'}]{a.text}" for a in s.agenda))
            if s.parking:
                lines.append("Parking: " + " ; ".join(f"{p.id}?{p.text}" for p in s.parking))
            if s.blocks:
                b_lines = []
                for b in s.blocks:
                    if b.block_type == "compare":
                        rows = " / ".join(f"{r.left} vs {r.right}" for r in b.rows)
                        b_lines.append(f"{b.id}[compare:{b.title}]({b.left_header} VS {b.right_header}: {rows})")
                    elif b.block_type == "matrix":
                        its = " | ".join(f"{it.id}[{it.quadrant or '?'}]:{it.text}" for it in b.items)
                        b_lines.append(f"{b.id}[matrix:{b.title} x={b.x_axis} y={b.y_axis}]({its})")
                    else:
                        its = " | ".join(f"{it.id}:{it.text}" + (f"({it.votes}v)" if it.votes else "") for it in b.items)
                        b_lines.append(f"{b.id}[{b.block_type}:{b.title}]({its})")
                lines.append("Blocks:\n  " + "\n  ".join(b_lines))
            if s.edges:
                lines.append("Edges: " + " ; ".join(f"{e.from_id}-[{e.kind}:{e.label}]->{e.to_id}" for e in s.edges))
            if s.decisions:
                lines.append("Decisions: " + " ; ".join(f"{d.id}:{d.text}" for d in s.decisions))
            if s.actions:
                lines.append("Actions: " + " ; ".join(f"{t.id}:{t.text}(@{t.owner or '?'}, DDL:{t.deadline or '?'})" for t in s.actions))
            return "\n".join(lines)

        if level == 1:
            lines = [
                f"Phase: {s.header.phase}",
                f"Header: {_cap(s.header.title, 60)} | HMW: {_cap(s.header.hmw, 100) if s.header.hmw else '(unset)'}",
            ]
            if s.agenda:
                lines.append("Agenda: " + " ; ".join(f"{a.id}[{'✓' if a.done else '□'}]{_cap(a.text, 40)}" for a in s.agenda))
            if s.parking:
                extra_p = f"(+{len(s.parking) - 5} older) " if len(s.parking) > 5 else ""
                lines.append("Parking: " + extra_p + " ; ".join(f"{p.id}?{_cap(p.text, 44)}" for p in s.parking[-5:]))
            if s.blocks:
                b_lines = []
                for b in s.blocks:
                    bt = _cap(b.title, 36)
                    if b.block_type == "compare":
                        tail = b.rows[-5:]
                        extra = f"(+{len(b.rows) - 5})" if len(b.rows) > 5 else ""
                        rows = " / ".join(f"{_cap(r.left, 24)} vs {_cap(r.right, 24)}" for r in tail)
                        b_lines.append(f"{b.id}[compare:{bt}]{extra}({rows})")
                    elif b.block_type == "matrix":
                        tail = b.items[-5:]
                        extra = f"(+{len(b.items) - 5})" if len(b.items) > 5 else ""
                        its = " | ".join(f"{it.id}[{it.quadrant or '?'}]:{_cap(it.text, 44)}" for it in tail)
                        b_lines.append(f"{b.id}[matrix:{bt}]{extra}({its})")
                    else:
                        tail = b.items[-5:]
                        extra = f"(+{len(b.items) - 5})" if len(b.items) > 5 else ""
                        its = " | ".join(f"{it.id}:{_cap(it.text, 48)}" for it in tail)
                        b_lines.append(f"{b.id}[{b.block_type}:{bt}]{extra}({its})")
                lines.append("Blocks:\n  " + "\n  ".join(b_lines))
            if s.edges:
                e_tail = s.edges[-12:]
                lines.append("Edges: " + " ; ".join(f"{e.from_id}->{e.to_id}" + (f"({e.label[:8]})" if e.label else "") for e in e_tail))
            if s.decisions:
                lines.append("Decisions: " + " ; ".join(f"{d.id}:{_cap(d.text, 56)}" for d in s.decisions[-6:]))
            if s.actions:
                lines.append("Actions: " + " ; ".join(f"{t.id}:{_cap(t.text, 56)}(@{t.owner or '?'}, {t.deadline or '?'})" for t in s.actions[-6:]))
            return "\n".join(lines)

        # level >= 2: ultra-compact emergency fallback (< 350 tokens even on giant boards)
        lines = [
            f"Phase: {s.header.phase}",
            f"Header: {_cap(s.header.title, 48)} | HMW: {_cap(s.header.hmw, 80) if s.header.hmw else '(unset)'}",
        ]
        if s.agenda:
            undone = [a for a in s.agenda if not a.done][:4]
            done_cnt = sum(1 for a in s.agenda if a.done)
            ag_s = " ; ".join(f"{a.id}:{_cap(a.text, 32)}" for a in undone)
            lines.append(f"Agenda(done={done_cnt}/{len(s.agenda)}): {ag_s}")
        if s.blocks:
            b_lines = []
            for b in s.blocks:
                cnt = len(b.rows) if b.block_type == "compare" else len(b.items)
                b_lines.append(f"{b.id}[{b.block_type}:{_cap(b.title, 28)}]({cnt} items)")
            lines.append("Blocks: " + " ; ".join(b_lines))
        if s.decisions:
            lines.append("Decisions: " + " ; ".join(f"{d.id}:{_cap(d.text, 40)}" for d in s.decisions[-3:]))
        if s.actions:
            lines.append("Actions: " + " ; ".join(f"{t.id}:{_cap(t.text, 40)}" for t in s.actions[-3:]))
        return "\n".join(lines)


def evaluate_board(state: BoardState, traces: list[TurnTrace]) -> QualityReport:
    counts = {"ink": 0, "red": 0, "aux": 0}
    if state.header.title not in ("", "Untitled Meeting", "未命名会议"):
        counts["ink"] += 1
    if state.header.hmw:
        counts["ink"] += 1
    counts["ink"] += len(state.agenda)
    counts["aux"] += len(state.parking)

    all_texts: list[str] = []
    for b in state.blocks:
        counts[b.color] += 1
        if b.block_type == "compare":
            counts["aux"] += max(1, len(b.rows))
            for r in b.rows:
                all_texts.extend([r.left, r.right])
        else:
            for it in b.items:
                counts[it.color] += 1
                all_texts.append(it.text)

    counts["red"] += len(state.decisions)
    for a in state.actions:
        counts["ink"] += 1
        if a.owner:
            counts["aux"] += 1
        if a.deadline:
            counts["red"] += 1

    total = sum(counts.values())
    ratio = (
        ColorRatio(ink=100.0, red=0.0, aux=0.0)
        if total == 0
        else ColorRatio(
            ink=round(counts["ink"] * 100.0 / total, 1),
            red=round(counts["red"] * 100.0 / total, 1),
            aux=round(counts["aux"] * 100.0 / total, 1),
        )
    )

    non_empty = [t for t in all_texts if t.strip()]
    verbose = [t for t in non_empty if len(t) > 28]
    avg_len = round(sum(len(t) for t in non_empty) / len(non_empty), 1) if non_empty else 0.0

    blob = " ".join(non_empty + [b.title for b in state.blocks] + [d.text for d in state.decisions] + [a.text for a in state.actions])
    symbols_used = [sym for sym in STANDARD_SYMBOLS if sym in blob]
    for b in state.blocks:
        if b.block_type == "compare" and "VS" not in symbols_used:
            symbols_used.append("VS")
        if b.block_type in ("flow", "diagram") and "→" not in symbols_used:
            symbols_used.append("→")
        for it in b.items:
            if it.symbol and it.symbol not in symbols_used:
                symbols_used.append(it.symbol)
    if state.edges and "→" not in symbols_used:
        symbols_used.append("→")
    if state.parking and "？" not in symbols_used:
        symbols_used.append("？")
    if any(a.done for a in state.agenda) and "✓" not in symbols_used:
        symbols_used.append("✓")

    action_comp = (
        round(
            sum((0.5 if a.owner else 0.0) + (0.5 if a.deadline else 0.0) for a in state.actions) * 100.0 / len(state.actions),
            1,
        )
        if state.actions
        else 100.0
    )
    dec_conf = (
        round(sum(1 for d in state.decisions if d.confirmed) * 100.0 / len(state.decisions), 1)
        if state.decisions
        else 100.0
    )
    zones_filled = {
        "top": bool(state.header.title not in ("", "Untitled Meeting", "未命名会议") or state.header.hmw),
        "left": bool(state.agenda or state.parking),
        "center": bool(state.blocks),
        "right": bool(state.decisions or state.actions),
    }
    zones_score = sum(1 for v in zones_filled.values() if v)
    restraint = round(sum(1 for t in traces if not t.ops) * 100.0 / len(traces), 1) if traces else 0.0
    item_count = sum(len(b.items) + len(b.rows) for b in state.blocks)

    warnings: list[str] = []
    if len(state.blocks) > 7:
        warnings.append(f"画布主题区块过多（{len(state.blocks)} 个，建议 3~6 个，点「整理板面」合并）")
    if total >= 6 and ratio.red > 26:
        warnings.append(f"红色强调占比偏高（{ratio.red}%，建议控制在 15% 左右）")
    if verbose:
        warnings.append(f"{len(verbose)} 条要点过长（>28 字符），建议进一步提炼关键词")
    if state.actions and action_comp < 75:
        warnings.append("部分待办缺少负责人或截止时间（DDL）")
    if len(state.blocks) >= 2 and not state.edges:
        warnings.append("区块间暂无连线箭头，可点「整理板面」生成结构关系")

    return QualityReport(
        total_elements=total,
        block_count=len(state.blocks),
        item_count=item_count,
        color_ratio=ratio,
        avg_label_len=avg_len,
        verbose_items=verbose,
        symbol_count=len(symbols_used),
        symbols_used=symbols_used,
        action_completeness=action_comp,
        decision_confirmed_ratio=dec_conf,
        zones_filled=zones_filled,
        zones_score=zones_score,
        restraint_ratio=restraint,
        warnings=warnings,
    )


def export_markdown(state: BoardState) -> str:
    h = state.header
    lines = [
        f"# {h.title}",
        "",
        f"- **Date**: {h.date}",
        f"- **Phase**: {h.phase}",
    ]
    if h.hmw:
        lines.append(f"- **HMW**: {h.hmw}")
    lines += ["", "## Agenda & Parking Lot", ""]
    for a in state.agenda:
        lines.append(f"- [{'x' if a.done else ' '}] {a.text}")
    if state.parking:
        lines += ["", "### Parking Lot", ""]
        for p in state.parking:
            lines.append(f"- ？ {p.text}")
    lines += ["", "## Discussion Whiteboard", ""]
    for b in state.blocks:
        lines.append(f"### {b.title} `({b.block_type})`")
        if b.block_type == "compare":
            lines.append(f"| {b.left_header or 'A'} | {b.right_header or 'B'} |")
            lines.append("| --- | --- |")
            for r in b.rows:
                lines.append(f"| {r.left} | {r.right} |")
        elif b.block_type == "flow":
            lines.append(" → ".join(it.text for it in b.items))
        elif b.block_type == "matrix":
            if b.x_axis or b.y_axis:
                lines.append(f"_Axes: X={b.x_axis or '-'}, Y={b.y_axis or '-'}_")
            for it in b.items:
                q = f"[{it.quadrant.upper()}] " if it.quadrant else ""
                lines.append(f"- {q}{it.text}")
        else:
            for it in b.items:
                mark = f"{it.symbol} " if it.symbol else ""
                v = f" ({it.votes}v)" if it.votes else ""
                lines.append(f"- {mark}{it.text}{v}")
        lines.append("")
    if state.edges:
        lines += ["### Links", ""]
        for e in state.edges:
            lbl = f" ({e.label})" if e.label else ""
            lines.append(f"- `{e.from_id}` → `{e.to_id}`{lbl}")
        lines.append("")
    lines += ["## Decisions & Actions", ""]
    for d in state.decisions:
        lines.append(f"- {'✓' if d.confirmed else '★'} {d.text}")
    if state.actions:
        lines += ["", "### Action Items", ""]
        for a in state.actions:
            owner = f" @{a.owner}" if a.owner else ""
            ddl = f" (DDL: {a.deadline})" if a.deadline else ""
            lines.append(f"- [{'x' if a.done else ' '}] {a.text}{owner}{ddl}")
    return "\n".join(lines).rstrip() + "\n"
