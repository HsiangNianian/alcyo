import asyncio
import unittest
from types import SimpleNamespace
from unittest.mock import AsyncMock, MagicMock, patch
import httpx2
from openai import APIStatusError

from app.agent import (
    Session,
    _update_rolling_summary,
    build_budgeted_user_prompt,
    detect_meeting_language,
    is_backchannel,
    process_utterance,
    split_long_utterance,
)
from app.asr import coalesce_segments
from app.board_state import BoardEngine, _block_est_size, _clean_text, _clean_title, evaluate_board, export_markdown
from app.llm import ContextOverflowError, _resolve_openai_base_url, call_llm_json, extract_json_object
from app.models import AgentConfig, BoardPatch, Utterance


class BoardLabTests(unittest.TestCase):
    def test_hierarchical_blocks_compare_flow_and_dedup(self):
        eng = BoardEngine()
        eng.apply_ops(
            [
                {"op": "set_header", "title": "Office Allocation | HMW: drop me", "hmw": "How might we assign rooms fairly?"},
                {"op": "add_agenda", "text": "Equipment & security"},
                {"op": "toggle_agenda", "id": "a1", "done": True},
                {"op": "add_parking", "text": "Check exact room sizes"},
                {
                    "op": "add_block",
                    "block_type": "cluster",
                    "title": "Gisela (Admin)",
                    "color": "ink",
                    "items": [{"text": "Noisy calls & moving", "color": "red", "symbol": "!"}],
                },
                {"op": "add_item", "block_id": "b1", "text": "Cannot share w/ 100% staff"},
                {"op": "add_item", "block_id": "b1", "text": "Noisy calls & moving"},
                {
                    "op": "add_block",
                    "block_type": "compare",
                    "title": "Grouping Split",
                    "left_header": "Admin",
                    "right_header": "Researchers",
                    "rows": [{"left": "Gisela only (noisy)", "right": "Quiet focus work"}],
                },
                {"op": "add_decision", "text": "Gisela gets solo room + fax"},
                {"op": "add_action", "text": "Present plan to admin", "owner": "Andre", "deadline": "the 2nd"},
            ]
        )
        self.assertEqual(eng.state.header.title, "Office Allocation")
        self.assertEqual(len(eng.state.blocks), 2)
        self.assertEqual(len(eng.state.blocks[0].items), 2)
        self.assertEqual(eng.state.blocks[0].items[0].votes, 1)
        self.assertEqual(eng.state.blocks[1].block_type, "compare")
        self.assertEqual(len(eng.state.blocks[1].rows), 1)

        eng.apply_patch(BoardPatch(action="confirm_decision", id="d1"))
        self.assertTrue(eng.state.decisions[0].confirmed)

        q = evaluate_board(eng.state, [])
        self.assertEqual(q.zones_score, 4)
        self.assertEqual(q.block_count, 2)
        self.assertEqual(q.action_completeness, 100.0)
        self.assertIn("VS", q.symbols_used)
        self.assertIn("✓", q.symbols_used)

        md = export_markdown(eng.state)
        self.assertIn("Gisela (Admin)", md)
        self.assertIn("| Admin | Researchers |", md)
        self.assertIn("Andre", md)

    def test_diagram_matrix_special_edges_and_tidy_preserve(self):
        eng = BoardEngine()
        eng.replace_from_consolidated(
            {
                "header": {"title": "模型链路", "hmw": "如何降低延迟？", "phase": "converging"},
                "agenda": [{"text": "拆解瓶颈", "done": True}],
                "parking": [{"text": "LoRA 动态切换"}],
                "blocks": [
                    {
                        "id": "b1",
                        "block_type": "diagram",
                        "title": "6GB 瓶颈",
                        "color": "red",
                        "items": [{"text": "ASR 占显存", "color": "red"}, {"text": "Thinking 拖慢"}],
                    },
                    {
                        "id": "b2",
                        "block_type": "matrix",
                        "title": "优先级矩阵",
                        "x_axis": "成本",
                        "y_axis": "收益",
                        "items": [{"text": "CPU int8 ASR", "quadrant": "tl", "color": "aux"}],
                    },
                ],
                "edges": [
                    {"from_id": "hmw", "to_id": "b1", "kind": "flow", "label": "拆解"},
                    {"from_id": "b1", "to_id": "b2", "kind": "cause", "label": "权衡"},
                    {"from_id": "b2", "to_id": "decisions", "kind": "flow", "label": "拍板"},
                ],
                "decisions": [{"text": "混合架构方案"}],
                "actions": [{"text": "基准测试", "owner": "ML", "deadline": "周五"}],
            }
        )
        self.assertEqual(len(eng.state.blocks), 2)
        self.assertEqual(eng.state.blocks[0].block_type, "diagram")
        self.assertEqual(eng.state.blocks[1].block_type, "matrix")
        self.assertEqual(eng.state.blocks[1].items[0].quadrant, "tl")
        self.assertEqual(len(eng.state.edges), 3)
        self.assertIn("hmw", eng.state.layout)
        self.assertIn("decisions", eng.state.layout)
        self.assertIn("actions", eng.state.layout)

        eng.apply_patch(BoardPatch(action="move_node", id="hmw", x=220, y=55))
        self.assertEqual(eng.state.layout["hmw"].x, 220)
        self.assertEqual(eng.state.layout["hmw"].y, 55)

        # Smart mark inference + manual mark_item + relayout
        self.assertEqual(eng.state.blocks[0].items[0].mark, "circle")
        eng.apply_patch(BoardPatch(action="mark_item", block_id="b1", id="i1", mark="highlight"))
        self.assertEqual(eng.state.blocks[0].items[0].mark, "highlight")
        eng.apply_patch(BoardPatch(action="relayout"))
        self.assertNotEqual(eng.state.layout["hmw"].x, 220)

        md = export_markdown(eng.state)
        self.assertIn("Links", md)
        self.assertIn("`hmw` → `b1`", md)

    def test_coalesce_segments(self):
        raw = [
            ("And then Andre and I", 0.0, 2.0),
            ("have to do presentations.", 2.1, 4.2),
            ("Later after a pause.", 7.0, 9.0),
        ]
        out = coalesce_segments(raw)
        self.assertEqual(len(out), 1)
        self.assertIn("And then Andre and I have to do presentations.", out[0][0])

    def test_live_growing_block_pushes_lower_block_without_overlap(self):
        eng = BoardEngine()
        eng.apply_ops(
            [
                {"op": "set_header", "title": "Office Plan", "hmw": "How might we group everyone fairly?"},
                {"op": "add_block", "block_type": "cluster", "title": "Proposed Groupings", "items": [{"text": "PhDs together"}]},
                {"op": "add_block", "block_type": "flow", "title": "Plan Pipeline", "items": [{"text": "Group"}, {"text": "Draft"}, {"text": "Execute"}]},
            ]
        )
        # Grow b1 with 6 multi-line bullets like live incremental turns do (NO tidy!)
        eng.apply_ops(
            [
                {"op": "add_item", "block_id": "b1", "text": "All Professors together in quiet focus zone"},
                {"op": "add_item", "block_id": "b1", "text": "Andre + Me handle Admin Presentations on the 2nd"},
                {"op": "add_item", "block_id": "b1", "text": "Security risk: Photocopier + Fax in hallway"},
                {"op": "add_item", "block_id": "b1", "text": "Security OK if wall attached (no removal possible)"},
                {"op": "add_item", "block_id": "b1", "text": "Resource constraint: 1 networked printer for 15 people"},
                {"op": "add_item", "block_id": "b1", "text": "Personal printers exist for some users already"},
            ]
        )
        b1, b2 = eng.state.blocks[0], eng.state.blocks[1]
        _, h1 = _block_est_size(b1)
        self.assertGreaterEqual(b2.y, b1.y + h1, f"Flow block b2 ({b2.y}) overlapped grown cluster b1 ({b1.y} + {h1})")

    def test_word_safe_truncation_and_generous_limits(self):
        long_title = "4B Model On-Device: Low-Latency Drawing Pipeline"
        self.assertEqual(_clean_title(long_title), long_title)
        long_hmw = "How might we achieve <0.8s latency for high-quality 4-quadrant drawing on 6GB VRAM?"
        self.assertEqual(_clean_text(long_hmw, 140), long_hmw)
        # Over-limit ASCII text must break cleanly on word boundary, never mid-word
        clipped = _clean_text("alpha beta gamma delta epsilon zeta eta", 24)
        self.assertTrue(clipped.endswith("…"))
        self.assertFalse(clipped.endswith("eps…"))
        self.assertNotIn("epsil", clipped)

    def test_detect_meeting_language(self):
        zh_mix = ["今天过端侧板书模型链路，用 CPU int8 跑 faster-whisper，GPU 跑 Qwen3.5。"]
        en_only = ["We need to decide room allocation for Gisela and the research team before Friday."]
        ja_text = ["香港の最高の景色を見るには、島から出て、空論のウォーターフロントに向かいましょう。バルセアの行動は、カタルネゴとスペインゴです。"]
        ko_text = ["오늘 회의에서는 지연 시간을 줄이는 아키텍처를 비교하고 결정합니다."]
        self.assertEqual(detect_meeting_language(zh_mix), "zh")
        self.assertEqual(detect_meeting_language(en_only), "en")
        self.assertEqual(detect_meeting_language(ja_text), "ja")
        self.assertEqual(detect_meeting_language(ko_text), "ko")

    def test_backchannel_and_json_extract(self):
        self.assertTrue(is_backchannel("嗯嗯，好的"))
        self.assertTrue(is_backchannel("yeah"))
        self.assertFalse(is_backchannel("Gisela should get a solo room."))
        parsed = extract_json_object("<think>x</think>```json\n{\"phase\":\"deciding\",\"ops\":[]}\n```")
        self.assertEqual(parsed["phase"], "deciding")

    def test_json_trailing_comma_and_truncation_salvage(self):
        trailing = '{"phase": "diverging", "ops": [{"op": "add_parking", "text": "check",},],}'
        p1 = extract_json_object(trailing)
        self.assertEqual(p1["phase"], "diverging")
        self.assertEqual(len(p1["ops"]), 1)

        truncated = (
            '{\n  "phase": "opening",\n  "ops": [\n'
            '    {"op": "set_header", "title": "香港観光", "hmw": "最高の景色はどこ？"},\n'
            '    {"op": "add_block", "block_type": "cluster", "title": "言語", "items": [{"text": "カタルーニャ語"}]},\n'
            '    {"op": "add_item", "block_id": "b1", "text": "途中まで'
        )
        p2 = extract_json_object(truncated)
        self.assertEqual(p2["phase"], "opening")
        self.assertEqual(len(p2["ops"]), 2)
        self.assertEqual(p2["ops"][0]["op"], "set_header")
        self.assertEqual(p2["ops"][1]["op"], "add_block")

    def test_summary_for_prompt_compression_levels(self):
        eng = BoardEngine()
        ops = [{"op": "set_header", "title": "超长架构评审会议", "hmw": "我们如何在长会议中保持板书简洁清晰并避免上下文溢出？"}]
        for i in range(1, 13):
            ops.append(
                {
                    "op": "add_block",
                    "block_type": "cluster",
                    "title": f"主题区块{i}",
                    "items": [{"text": f"详细讨论条目{i}-1关于延迟显存与并发稳定性的评估结果"}],
                }
            )
        eng.apply_ops(ops)
        for b in eng.state.blocks:
            eng.apply_ops(
                [
                    {"op": "add_item", "block_id": b.id, "text": f"补充要点{b.id}-{j}关于长会议滚动摘要与预算裁剪的实测结论"}
                    for j in range(2, 7)
                ]
            )
        lv0 = eng.summary_for_prompt(0)
        lv1 = eng.summary_for_prompt(1)
        lv2 = eng.summary_for_prompt(2)
        self.assertLess(len(lv2), len(lv1))
        self.assertLess(len(lv1), len(lv0))
        for b in eng.state.blocks:
            self.assertIn(f"{b.id}[", lv2)

    def test_budgeted_prompt_auto_compresses_for_tight_window(self):
        eng = BoardEngine()
        for i in range(1, 10):
            eng.apply_ops(
                [
                    {
                        "op": "add_block",
                        "block_type": "cluster",
                        "title": f"Module {i} Architecture",
                        "items": [{"text": f"Detailed benchmark note {i}-{j} comparing latency and memory usage"} for j in range(1, 7)],
                    }
                ]
            )
        recent = [
            Utterance(id=f"u{k}", speaker="Lead", text="我们继续讨论显存占用、延迟优化、模型量化和长会议滚动摘要策略。" * 4)
            for k in range(1, 11)
        ]
        cur = Utterance(id="u11", speaker="ML", text="请总结本轮新增的风险点与下周行动项。" * 3)
        cfg = AgentConfig(context_window=2048)
        sys_prompt = "You are a facilitator. " * 25
        _prompt, used_level, est_tok = build_budgeted_user_prompt(
            eng, recent, cur, "zh", cfg, sys_prompt, rolling_summary="[Lead] 旧讨论内容 " * 12, max_output_tokens=512
        )
        self.assertGreaterEqual(used_level, 1)
        self.assertLessEqual(est_tok, 2048 - 512)

    def test_split_long_utterance(self):
        para = "这是一个关于端侧大模型长会议板书系统的详细讨论句子，包含 Qwen3.5 和 CPU int8 优化细节。" * 32
        chunks = split_long_utterance(para, max_chars=900)
        self.assertGreaterEqual(len(chunks), 2)
        for ch in chunks:
            self.assertLessEqual(len(ch), 900)
        rejoined = "".join(c.replace(" ", "") for c in chunks)
        self.assertEqual(rejoined, para.replace(" ", ""))

    def test_rolling_summary_bounded(self):
        sess = Session(id="roll1")
        for i in range(1, 26):
            sess.transcript.append(
                Utterance(id=f"u{i}", speaker="Lead", text=f"第{i}轮讨论了延迟优化方案、显存预算控制与板书视觉分级规范。")
            )
            _update_rolling_summary(sess)
        self.assertTrue(sess.rolling_summary)
        self.assertLessEqual(len(sess.rolling_summary), 520)

    def test_process_utterance_overflow_fallback(self):
        async def _run():
            sess = Session(id="ovf1")
            sess.config.auto_consolidate = False
            mock_call = AsyncMock(
                side_effect=[
                    ContextOverflowError("context_length_exceeded: prompt too long"),
                    ({"phase": "diverging", "ops": [{"op": "add_parking", "text": "确认上下文上限"}]}, "{}", 42),
                ]
            )
            with patch("app.agent.call_llm_json", mock_call):
                trace = await process_utterance(sess, "Lead", "如果长会议超出上下文限制，我们要确保自动降级不丢数据。")
            self.assertIsNone(trace.error)
            self.assertEqual(len(trace.ops), 1)
            self.assertEqual(len(sess.engine.state.parking), 1)
            self.assertTrue(any("上下文超限自动降级" in n for n in trace.applied_notes))

        asyncio.run(_run())

    def test_openai_sdk_url_resolution_and_overflow_mapping(self):
        self.assertEqual(
            _resolve_openai_base_url(AgentConfig(provider="ollama", base_url="http://127.0.0.1:11434")),
            "http://127.0.0.1:11434/v1",
        )
        self.assertEqual(
            _resolve_openai_base_url(AgentConfig(provider="ollama", base_url="http://127.0.0.1:11434/v1/")),
            "http://127.0.0.1:11434/v1",
        )
        self.assertEqual(
            _resolve_openai_base_url(AgentConfig(provider="openai", base_url="https://dashscope.aliyuncs.com/compatible-mode/v1")),
            "https://dashscope.aliyuncs.com/compatible-mode/v1",
        )
        self.assertEqual(
            _resolve_openai_base_url(AgentConfig(provider="openai", base_url="https://api.openai.com")),
            "https://api.openai.com/v1",
        )

        async def _run_ok():
            fake_resp = SimpleNamespace(
                choices=[SimpleNamespace(message=SimpleNamespace(content='{"phase":"opening","ops":[]}'), finish_reason="stop")]
            )
            fake_client = MagicMock()
            fake_client.__aenter__ = AsyncMock(return_value=fake_client)
            fake_client.__aexit__ = AsyncMock(return_value=False)
            fake_client.chat.completions.create = AsyncMock(return_value=fake_resp)
            with patch("app.llm._make_client", return_value=fake_client):
                parsed, raw, _ms = await call_llm_json(AgentConfig(provider="ollama", think=False), "sys", "usr")
            self.assertEqual(parsed, {"phase": "opening", "ops": []})
            self.assertIn('"opening"', raw)
            sent_kwargs = fake_client.chat.completions.create.call_args.kwargs
            self.assertEqual(sent_kwargs["extra_body"]["reasoning_effort"], "none")
            self.assertEqual(sent_kwargs["extra_body"]["options"]["num_ctx"], 8192)

        async def _run_overflow():
            req = httpx2.Request("POST", "http://127.0.0.1:11434/v1/chat/completions")
            resp = httpx2.Response(400, json={"error": {"message": "context_length_exceeded: prompt too long"}}, request=req)
            err = APIStatusError("context_length_exceeded: prompt too long", response=resp, body=None)
            fake_client = MagicMock()
            fake_client.__aenter__ = AsyncMock(return_value=fake_client)
            fake_client.__aexit__ = AsyncMock(return_value=False)
            fake_client.chat.completions.create = AsyncMock(side_effect=err)
            with patch("app.llm._make_client", return_value=fake_client):
                with self.assertRaises(ContextOverflowError):
                    await call_llm_json(AgentConfig(provider="openai"), "sys", "usr")

        asyncio.run(_run_ok())
        asyncio.run(_run_overflow())


if __name__ == "__main__":
    unittest.main()
