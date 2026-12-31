from __future__ import annotations

import asyncio
import os
import tempfile
from collections import defaultdict
from typing import Any

from fastapi import FastAPI, File, HTTPException, Query, UploadFile, WebSocket, WebSocketDisconnect
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import PlainTextResponse

from .agent import Session, consolidate_session, create_session, process_utterance, rerun_session
from .asr import LocalASR, StreamEndpointDetector
from .board_state import export_markdown
from .llm import list_ollama_models
from .models import BoardPatch, ConfigPatch, ReplayStepRequest, SessionView, UtteranceRequest
from .prompts import DEFAULT_SYSTEM_PROMPT
from .scenarios import SCENARIOS, list_scenarios

app = FastAPI(title="Alcyo Board Lab API", version="0.2.0")

app.add_middleware(
    CORSMiddleware,
    allow_origins=["*"],
    allow_credentials=True,
    allow_methods=["*"],
    allow_headers=["*"],
)

sessions: dict[str, Session] = {}
ws_clients: dict[str, set[WebSocket]] = defaultdict(set)
asr_engine = LocalASR()


def get_or_404(session_id: str) -> Session:
    sess = sessions.get(session_id)
    if sess is None:
        raise HTTPException(status_code=404, detail=f"Session not found: {session_id}")
    return sess


async def broadcast(session_id: str, payload: dict[str, Any]) -> None:
    dead: list[WebSocket] = []
    for ws in list(ws_clients.get(session_id, set())):
        try:
            await ws.send_json(payload)
        except Exception:
            dead.append(ws)
    for ws in dead:
        ws_clients[session_id].discard(ws)


@app.get("/api/health")
async def health() -> dict[str, Any]:
    ollama_models = await list_ollama_models()
    return {
        "ok": True,
        "ollama_reachable": len(ollama_models) > 0,
        "ollama_models": ollama_models,
        "asr": {
            "model": asr_engine.model_name,
            "loaded": asr_engine.loaded,
            "loading": asr_engine.loading,
            "error": asr_engine.last_error,
            "device": "cpu (int8, 4 threads)",
        },
        "default_prompt": DEFAULT_SYSTEM_PROMPT,
    }


@app.get("/api/scenarios")
async def get_scenarios() -> dict[str, Any]:
    return {"scenarios": list_scenarios()}


@app.post("/api/sessions", response_model=SessionView)
async def post_session() -> SessionView:
    sess = create_session()
    sessions[sess.id] = sess
    return sess.to_view()


@app.get("/api/sessions/{session_id}", response_model=SessionView)
async def get_session(session_id: str) -> SessionView:
    return get_or_404(session_id).to_view()


@app.post("/api/sessions/{session_id}/reset", response_model=SessionView)
async def reset_session(session_id: str) -> SessionView:
    sess = get_or_404(session_id)
    sess.reset_board_keep_config()
    view = sess.to_view()
    await broadcast(session_id, {"type": "state", "session": view.model_dump()})
    return view


@app.post("/api/sessions/{session_id}/consolidate")
async def post_consolidate(session_id: str) -> dict[str, Any]:
    sess = get_or_404(session_id)
    await broadcast(session_id, {"type": "status", "busy": True, "label": "正在整理收敛板面…"})
    try:
        res = await consolidate_session(sess)
        view = sess.to_view()
        await broadcast(session_id, {"type": "state", "session": view.model_dump()})
        return {**res, "session": view.model_dump()}
    except Exception as exc:
        view = sess.to_view()
        return {"ok": False, "error": str(exc), "latency_ms": 0, "session": view.model_dump()}
    finally:
        await broadcast(session_id, {"type": "status", "busy": False, "label": ""})


@app.post("/api/sessions/{session_id}/utterance")
async def post_utterance(session_id: str, req: UtteranceRequest) -> dict[str, Any]:
    sess = get_or_404(session_id)
    if not req.text.strip():
        raise HTTPException(status_code=400, detail="Utterance text cannot be empty")
    await broadcast(session_id, {"type": "status", "busy": True, "label": f"正在提炼：{req.text[:18]}…"})
    trace = await process_utterance(sess, req.speaker, req.text, source=req.source)
    view = sess.to_view()
    await broadcast(session_id, {"type": "state", "session": view.model_dump(), "trace": trace.model_dump()})
    await broadcast(session_id, {"type": "status", "busy": False, "label": ""})
    return {"trace": trace.model_dump(), "session": view.model_dump()}


@app.post("/api/sessions/{session_id}/replay-step")
async def post_replay_step(session_id: str, req: ReplayStepRequest) -> dict[str, Any]:
    sess = get_or_404(session_id)
    scenario = SCENARIOS.get(req.scenario_id)
    if scenario is None:
        raise HTTPException(status_code=404, detail=f"Scenario not found: {req.scenario_id}")
    if sess.scenario_id != req.scenario_id:
        sess.scenario_id = req.scenario_id
        sess.replay_index = 0
    turns = scenario["turns"]
    if sess.replay_index >= len(turns):
        return {"done": True, "session": sess.to_view().model_dump()}
    turn = turns[sess.replay_index]
    sess.replay_index += 1
    await broadcast(session_id, {"type": "status", "busy": True, "label": f"第 {sess.replay_index}/{len(turns)} 轮…"})
    trace = await process_utterance(sess, turn["speaker"], turn["text"], source="replay")
    view = sess.to_view()
    await broadcast(session_id, {"type": "state", "session": view.model_dump(), "trace": trace.model_dump()})
    await broadcast(session_id, {"type": "status", "busy": False, "label": ""})
    return {
        "done": sess.replay_index >= len(turns),
        "turn_index": sess.replay_index,
        "total_turns": len(turns),
        "trace": trace.model_dump(),
        "session": view.model_dump(),
    }


@app.post("/api/sessions/{session_id}/rerun", response_model=SessionView)
async def post_rerun(session_id: str) -> SessionView:
    sess = get_or_404(session_id)
    await broadcast(session_id, {"type": "status", "busy": True, "label": "正在用新 Prompt 重跑整场会议…"})
    await rerun_session(sess)
    view = sess.to_view()
    await broadcast(session_id, {"type": "state", "session": view.model_dump()})
    await broadcast(session_id, {"type": "status", "busy": False, "label": ""})
    return view


@app.patch("/api/sessions/{session_id}/config", response_model=SessionView)
async def patch_config(session_id: str, patch: ConfigPatch) -> SessionView:
    sess = get_or_404(session_id)
    for k, v in patch.model_dump(exclude_none=True).items():
        setattr(sess.config, k, v)
    view = sess.to_view()
    await broadcast(session_id, {"type": "state", "session": view.model_dump()})
    return view


@app.patch("/api/sessions/{session_id}/board", response_model=SessionView)
async def patch_board(session_id: str, patch: BoardPatch) -> SessionView:
    sess = get_or_404(session_id)
    sess.engine.apply_patch(patch)
    view = sess.to_view()
    await broadcast(session_id, {"type": "state", "session": view.model_dump()})
    return view


@app.post("/api/asr/warmup")
async def asr_warmup() -> dict[str, Any]:
    loop = asyncio.get_running_loop()
    await loop.run_in_executor(None, asr_engine.ensure_loaded)
    return {"ok": True, "model": asr_engine.model_name, "loaded": asr_engine.loaded}


@app.post("/api/sessions/{session_id}/audio")
async def upload_audio(
    session_id: str,
    file: UploadFile = File(...),
    speaker: str = Query("Audio"),
    language: str = Query("auto"),
) -> dict[str, Any]:
    sess = get_or_404(session_id)
    suffix = os.path.splitext(file.filename or "audio.wav")[1] or ".wav"
    with tempfile.NamedTemporaryFile(suffix=suffix, delete=False) as tmp:
        tmp.write(await file.read())
        tmp_path = tmp.name
    try:
        await broadcast(session_id, {"type": "status", "busy": True, "label": "本地 ASR 转写并合并语义轮次…"})
        loop = asyncio.get_running_loop()
        turns = await loop.run_in_executor(None, asr_engine.transcribe_audio_file, tmp_path, language)
        results = []
        for idx, (text, _, _) in enumerate(turns, start=1):
            await broadcast(session_id, {"type": "status", "busy": True, "label": f"整理第 {idx}/{len(turns)} 轮板书…"})
            trace = await process_utterance(sess, speaker, text, source="audio")
            results.append(trace.model_dump())
            await broadcast(session_id, {"type": "state", "session": sess.to_view().model_dump(), "trace": trace.model_dump()})
        # Final polish pass for uploaded recordings so the result is clean and consolidated
        if len(turns) >= 3:
            await broadcast(session_id, {"type": "status", "busy": True, "label": "最终归并整理板面…"})
            try:
                await consolidate_session(sess)
            except Exception:
                pass
            await broadcast(session_id, {"type": "state", "session": sess.to_view().model_dump()})
        await broadcast(session_id, {"type": "status", "busy": False, "label": ""})
        return {"segments": len(turns), "traces": results, "session": sess.to_view().model_dump()}
    finally:
        try:
            os.remove(tmp_path)
        except OSError:
            pass


@app.get("/api/sessions/{session_id}/export/markdown", response_class=PlainTextResponse)
async def get_export_markdown(session_id: str) -> str:
    return export_markdown(get_or_404(session_id).engine.state)


@app.websocket("/ws/session/{session_id}")
async def ws_session(websocket: WebSocket, session_id: str) -> None:
    if session_id not in sessions:
        await websocket.close(code=4404)
        return
    await websocket.accept()
    ws_clients[session_id].add(websocket)
    try:
        await websocket.send_json({"type": "state", "session": sessions[session_id].to_view().model_dump()})
        while True:
            await websocket.receive_text()
    except WebSocketDisconnect:
        pass
    finally:
        ws_clients[session_id].discard(websocket)


@app.websocket("/ws/audio/{session_id}")
async def ws_audio(
    websocket: WebSocket,
    session_id: str,
    language: str = Query("auto"),
    speaker: str = Query("Me"),
) -> None:
    if session_id not in sessions:
        await websocket.close(code=4404)
        return
    await websocket.accept()
    vad = StreamEndpointDetector()
    loop = asyncio.get_running_loop()
    sess = sessions[session_id]
    try:
        while True:
            msg = await websocket.receive()
            if "bytes" in msg and msg["bytes"]:
                was_active = vad.in_speech
                utter_pcm = vad.feed(msg["bytes"])
                if vad.in_speech != was_active:
                    await broadcast(session_id, {"type": "vad", "speaking": vad.in_speech})
                if utter_pcm is not None:
                    await broadcast(session_id, {"type": "status", "busy": True, "label": "语音识别中…"})
                    text = await loop.run_in_executor(None, asr_engine.transcribe_pcm16, utter_pcm, language)
                    if text:
                        trace = await process_utterance(sess, speaker, text, source="mic")
                        await broadcast(session_id, {"type": "state", "session": sess.to_view().model_dump(), "trace": trace.model_dump()})
                    await broadcast(session_id, {"type": "status", "busy": False, "label": ""})
            elif "text" in msg and msg["text"] == "flush":
                utter_pcm = vad.flush()
                if utter_pcm is not None:
                    await broadcast(session_id, {"type": "status", "busy": True, "label": "语音识别中…"})
                    text = await loop.run_in_executor(None, asr_engine.transcribe_pcm16, utter_pcm, language)
                    if text:
                        trace = await process_utterance(sess, speaker, text, source="mic")
                        await broadcast(session_id, {"type": "state", "session": sess.to_view().model_dump(), "trace": trace.model_dump()})
                    await broadcast(session_id, {"type": "status", "busy": False, "label": ""})
    except WebSocketDisconnect:
        pass
