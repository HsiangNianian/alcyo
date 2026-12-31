# Alcyo Board Lab

Standalone facilitator whiteboard lab for rapidly iterating on Alcyo's live meeting board agent, local/cloud LLM routing, speech pipeline, and hand-drawn marker canvas.

## Quick Start

```bash
cd board-lab
./start.sh
```

`start.sh` automatically copies Alcyo's built-in handwriting fonts from `../assets/fonts/hands/*.ttf` into `frontend/public/fonts/` (not duplicated in git), then starts:

- **Backend**: `http://127.0.0.1:8765` (docs at `/docs`)
- **Frontend**: `http://127.0.0.1:5173`

### Manual Setup

```bash
# Backend (FastAPI + official openai Python SDK + faster-whisper CPU int8)
cd backend
uv sync
uv run python tests_board.py
uv run uvicorn app.main:app --host 0.0.0.0 --port 8765

# Frontend (React + Vite + TypeScript)
cd ../frontend
pnpm install
pnpm dev --host 0.0.0.0 --port 5173
```

## Highlights

### Backend (`backend/`)
- **Unified `openai` Python SDK (`AsyncOpenAI`)** in `app/llm.py`:
  - Supports **local Ollama** (`/v1/chat/completions`, passing `options.num_ctx` and `reasoning_effort: "none"` when Thinking is off) and **cloud OpenAI-compatible APIs** (with optional `api_key` or `OPENAI_API_KEY`).
  - Tolerant JSON parsing (strips `<think>` / fences / trailing commas), truncated `ops` salvage, and single compact-JSON retry.
- **Long-meeting context management** in `app/agent.py` & `app/board_state.py`:
  - Configurable `context_window` (`4K` / `8K` / `16K` / `32K`, default `8K`).
  - 3-level board summary compression (`Lv0` full → `Lv1` compact → `Lv2` ultra-compact).
  - Zero-LLM bounded rolling summary for turns outside `recent[-5:]`.
  - Automatic sentence-boundary splitting for oversized utterances (`> 900` chars).
  - Runtime `ContextOverflowError` fallback retry at `Lv2`.
- **Native multi-language routing**: detects `ja`, `ko`, `zh`, and `en` and keeps spoken terminology verbatim.
- **Pure-code live overlap prevention** (`resolve_overlaps`) after every incremental update.
- **Local ASR**: `faster-whisper` (`small`, CPU `int8`, 4 threads) to reserve GPU VRAM for local LLMs.

### Frontend (`frontend/`)
- **Open freeform marker whiteboard** (single editable top title + draggable/editable in-canvas HMW, Agenda, Parking Cloud, Decisions, and Actions).
- **5 visual block types**: `flow`, `diagram` (mind-map), `compare` (T-chart with `VS`), `matrix` (2×2 hatched quadrant), and `cluster` (brace/underline/cloud/callout).
- **Stroke-by-stroke ("一笔一画") handwriting** using compact stroke packs (`public/strokes/latin.json` + `public/strokes/hanzi.json.gz`), with speed controls (`0.5× | 1× | 2× | Off`), replay, and an `一笔一画 / Strokes` toggle (switching cleanly to left-to-right wipe).
- **3-stage choreography**: arrows & frames → text → circles, highlighter swipes, underlines, strikes, checkmarks, and hand-drawn SVG stars.
- **Hides cramped unlabeled arrows** (`len < 36` radial / `len < 48` inter-block without label).
- **2× WYSIWYG PNG export** via `html-to-image` (embeds built-in handwriting TTFs and collapses in-flight stroke animations cleanly).
- **Prompt Studio panel**: switch Ollama vs OpenAI-compatible provider, enter `api_key`, choose `context_window`, board language, auto-consolidate, thinking toggle, temperature, and live prompt editing.

## Regenerating Stroke Packs

```bash
ALCYO_ASSETS_DIR=/path/to/alcyo/assets python3 scripts/build_stroke_pack.py
```
