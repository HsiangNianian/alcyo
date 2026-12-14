# Pipeline figure: facts and sources

Audited 2026-12-11 for `figure.tex` (standalone check: `pipeline-standalone.tex`; captions `caption.en.tex`,
`caption.zh.tex`; table `params-table.tex`). The previous audit (2026-12-02, origin/main `3638163`) is kept with the
earlier figure, `pipeline-ieee.tex`, in the git-ignored working folder `promo/research/pipeline-figure/`.

**Which "main".** This audit reads origin/main at `1df0017` (merge of #452, iPad fixes from TestFlight 0.36.1,
2026-12-11), 259 commits after `3638163`. Every `file:line` below refers to `1df0017`. Since `3638163`, of the files the
speech side cites, `crates/board/src/speakers.rs`, `crates/audio/src/system.rs`, `crates/models/src/lib.rs`,
`crates/models/src/voice/catalogue.rs` and `eval/asr/README.md` are unchanged; `crates/audio/src/lib.rs` grew by about
200 lines (every line number moved), `turns.rs` lost 2 lines (numbers after `:257` are 2 lower), `drafts.rs` changed
2 lines in place. The board side changed most: `crates/agent/src/batch.rs`, `arrange.rs`, `crates/board/src/tidy.rs` are
new, `consolidate.rs` and `crates/agent/src/lib.rs` changed.

Markers, relative to the 12-02 figure: **CHANGED** = drawn differently now; **NEW** = not drawn before (in the figure,
caption or table unless it says "not drawn"); **SAME** = checked, still true (line numbers updated); **UNCONFIRMED** =
not settled from the code.

## Layout

| Fact | Status | Source |
| --- | --- | --- |
| The figure now has a third row, the board, read right to left from the Turns block: Batches, Board model, Board, Tidy. Row 1's last block, "Board", became "Turns". Width 18.10 cm (IEEEtran a4 `\textwidth` = 516 pt = 18.13 cm; the 12-02 figure at 18.19 cm overflowed it) | **CHANGED** | measured with `\typeout{\the\textwidth}` in `\documentclass[10pt,a4paper,conference]{IEEEtran}` |
| Names namespaced (`alcyo*` colours and macros; the paper's preamble already has `ink`); no `decorations.pathreplacing` (braces drawn as brackets) | **CHANGED** (typesetting only) | `../preamble.tex:26` loads `calc, arrows.meta` among others |

## Audio input

| Fact | Status | Source |
| --- | --- | --- |
| Microphone, computer audio or both on desktop | SAME | `crates/audio/src/listen.rs:25-33` |
| iPad: microphone always; its own sound ("computer"/"both") from iPadOS 27 through ScreenCaptureKit | **CHANGED** (was "iPad: mic") | `crates/audio/src/listen.rs:35-45`, `:75-82`; `crates/audio/src/device_sound.rs:7-13`; `crates/audio/src/sck.rs:1-9` |
| 16 kHz mono; VAD windows of 512 samples = 32 ms | SAME | `crates/keep/src/lib.rs:10`; `crates/audio/src/lib.rs:106` |

## Segmentation (Silero VAD)

| Fact | Status | Source |
| --- | --- | --- |
| Silero VAD, threshold 0.5, min speech 0.25 s | SAME | `crates/audio/src/lib.rs:806-813` |
| 0.45 s pause ends a sentence; 10 s maximum; soft cut after 4 s; 1 s pre-roll | SAME | `crates/audio/src/lib.rs:107-121` |
| The VAD model comes with the app; a missing file is now an error ("not downloaded") rather than a path handed to sherpa-onnx | SAME (VAD bundled) / NEW (not drawn) | `crates/models/src/voice/mod.rs:561`; `crates/audio/src/lib.rs:800-804` |

## Optional models, loaded only when downloaded (new since 12-02)

| Fact | Status | Source |
| --- | --- | --- |
| Every model file is used only when it is there and not empty (`model_file`); a download in progress is `<name>.part` | **NEW** (caption, prose) | `crates/audio/src/lib.rs:64-70`; used for Parakeet `:484-495`, ReazonSpeech `:503-513`, SenseVoice `:521-546`, drafts `crates/audio/src/drafts.rs:56`, `:76`, diarization `crates/audio/src/turns.rs:258` |
| Speaker (CAM++) and diarization models missing at start are looked for again every 5 s and used from then on, without restarting listening | **NEW** (caption, prose) | `crates/audio/src/lib.rs:72-77`, `:768-786` (`load_speaker`), `:914-938` (`look_for_models`), `:940-952` |
| A resumed voice-pack download counts what is already on disk | not drawn | `crates/models/src/voice/mod.rs:419-452` |

## Diarization (Sortformer)

| Fact | Status | Source |
| --- | --- | --- |
| Nemotron-3-Diarization (streaming Sortformer) through the sherpa-onnx fork | SAME | `crates/audio/src/turns.rs:1-3`, `:28` |
| 8 slots, a frame every 80 ms | SAME (8 from the doc comment; read at run time from `num_speakers()`) | `crates/audio/src/turns.rs:2-3`, `:269`; `crates/board/src/speakers.rs:104` |
| Default latency Slow = 1.04 s (9 / 4 frames), 2 threads | SAME | `crates/audio/src/lib.rs:215`; `crates/audio/src/turns.rs:35-36`, `:48`, `:262` |
| Silence over 10 s left out | SAME | `crates/audio/src/lib.rs:237`, `:1019-1024` |
| Turned off when slower than 0.8 of real time over 90 s, or when it stops answering for 60 s | SAME (stall not drawn) | `crates/audio/src/turns.rs:216-223`, `:354-360`; `crates/audio/src/lib.rs:1112-1126` |
| Backlog > 10 s drops the queue and starts a new stream | SAME | `crates/audio/src/turns.rs:220`, `:313`, `:361`; `crates/audio/src/lib.rs:1127-1154` |
| Ships in the "Tell speakers apart" pack with CAM++ | SAME | `crates/models/src/voice/mod.rs:43-44` |

## Turn splitting

| Fact | Status | Source |
| --- | --- | --- |
| Active above 0.5; runs under 3 frames (0.24 s) are flicker | SAME | `crates/audio/src/turns.rs:57-59` |
| "Also speaking" from 4 frames (0.32 s); overlap never cuts | SAME | `crates/audio/src/turns.rs:7-8`, `:61`, `:428-431` |
| Pieces under 0.25 s dropped | SAME | `crates/audio/src/lib.rs:242`, `:1145` |
| A sentence waits until the slots cover its end | SAME | `crates/audio/src/lib.rs:1137-1141` |

## Recognition

| Fact | Status | Source |
| --- | --- | --- |
| SenseVoice first; English → Parakeet, kana (≥ 0.3 s) → ReazonSpeech, Korean (or Japanese when Chinese is chosen) → SenseVoice forced to zh | SAME | `crates/audio/src/lib.rs:316-332` (`read_again`), `:407`, `:608-655` (`hear`), `:678-685` (`as_chinese`) |
| Meeting language English: Parakeet hears everything | SAME (prose only) | `crates/audio/src/lib.rs:618-622` |
| A sentence under 1.2 s read as English is, unless English is spoken lately (or chosen), held and read with the next one if it starts within 2.5 s and is the same slot (#401, FLEURS ja) | **NEW** (table, prose; not drawn) | `crates/audio/src/lib.rs:335-397` (`SHORT`, `JOIN_GAP`, `short_english`, `joins`), `:631-640`, `:1157-1196` |
| Apple's recognizer (SpeechAnalyzer or SFSpeechRecognizer; helper process on a Mac, built in on the iPad) | SAME | `crates/audio/src/system.rs:1-5`; `crates/ui/src/pipeline.rs:70-100` |
| Voice packs: 中文 (SenseVoice; its doc now says it hears Cantonese and English mixed into Chinese), Live captions, English, 日本語, Tell speakers apart | SAME (pack wording changed, not drawn) | `crates/models/src/voice/mod.rs:33-49`; `crates/ui/i18n/en.ftl:871-885`; `README.md:25` |
| Packs ticked first by system language | SAME (not drawn) | `crates/models/src/voice/mod.rs:116-121` |
| Glossary rewrites names in final lines; the heard text kept as `rawText` | SAME (prose) | `crates/ui/src/app.rs:5281`; `crates/ui/src/people_ui.rs:370`, `:391` |

## Voiceprint

| Fact | Status | Source |
| --- | --- | --- |
| CAM++ (`campplus_zh_en`) on every piece ≥ 0.8 s | SAME | `crates/audio/src/lib.rs:73`, `:246`, `:1231-1250` |

## Naming (cascade)

| Fact | Status | Source |
| --- | --- | --- |
| (0) a meeting of one ticked person; (1) saved person; (2) voice heard (cos ≥ 0.5), else slot's voice, else new voice if ≥ 1.5 s; (3) slot's last name; (4) last speaker; (5) new speaker | SAME (chips 1-5 as drawn on 12-02) | `crates/ui/src/people_ui.rs:224-290` (`name_speaker`); called from `crates/ui/src/app.rs:7309-7316` (`who_spoke`), `crates/ui/src/import_ui.rs:1458`, `:1504` |
| Voice heard: cosine ≥ 0.5; at most 8 voices or the number given | SAME | `crates/board/src/speakers.rs:13`, `:95-104`; `crates/meetings/src/live.rs:551-561`, `:687-698` |
| A slot named before its voice could tell becomes the saved person unless its speech is more like someone else or under cosine 0.25 | SAME (not drawn) | `crates/ui/src/people_ui.rs:248-256`, `:296-314` |

## People

| Fact | Status | Source |
| --- | --- | --- |
| RECOGNISE 0.55, TICKED_BONUS 0.03 (→ 0.52), MARGIN 0.06, RECOGNISE_SECONDS 1.5, SPEAKER_SECONDS 5, MIN_SECONDS 12, READ_SECONDS 15, QUIET_DB −42, OTHER_VOICE 0.3, at most 16 people in the prompt | SAME | `crates/agent/src/people.rs:28-50` |
| Match rules: best ≥ threshold, ahead of runner-up by 0.06 (bonuses included), ahead of every unnamed meeting voice by 0.06; whole speaker after 5 s | SAME | `crates/agent/src/people.rs:330-366` |
| Enrolment in 3 s stretches | SAME | `crates/audio/src/file.rs:431`, `:471-` |
| A voiceprint now keeps its samples (`parts`), each removable; the centroid is their seconds-weighted mean at unit length | **CHANGED** (not drawn) | `crates/agent/src/people.rs:87-190`, `:266-290` |

## Live captions (drafts)

| Fact | Status | Source |
| --- | --- | --- |
| `DraftWith::ByLanguage`: streaming Zipformer for Chinese (Live pack), re-reading for English/Japanese | SAME | `crates/ui/src/pipeline.rs:151`; `crates/audio/src/lib.rs:871-891`, `:1039-1084` |
| Re-read step ≥ 1/3 s and ≥ 25 % more; only what two readings agree on | SAME | `crates/audio/src/drafts.rs:44`; `crates/audio/src/lib.rs:1065-1069` |
| No drafts with Apple's recognizer | SAME (not drawn) | `crates/audio/src/lib.rs:887-890` |
| Grey draft replaced by its sentence, not saved | SAME | `crates/ui/src/app.rs:3375-3383` |

## Turns (block 7 of row 1)

| Fact | Status | Source |
| --- | --- | --- |
| The board hears whole turns: a speaker's next piece within 1.2 s continues the turn; ≤ 160 characters; a short remark by someone else falls into the turn | **NEW** in figure (existed on 12-02, not drawn) | `crates/agent/src/turns.rs:1-25` |
| A turn is drawn after 1 s quiet (2.5 s without drafts), at most 15 s | **NEW** ("quiet 1 s"; table) | `crates/agent/src/lib.rs:1185-1192` |
| Six earlier lines go with a turn | NEW (table, prose) | `crates/agent/src/lib.rs:44-47` |

## Batches (new)

| Fact | Status | Source |
| --- | --- | --- |
| Queued turns go in batches, one request each, in order, a turn never split; queues form when the model is busy/loading, the iPad is in the background, lines are drawn again, or an import catches up | **NEW** | `crates/agent/src/batch.rs:1-11`; `crates/agent/src/lib.rs:2312-2321` |
| Local budget: `-c 6144` less prompt (3300 + 2000/3 + 2000/4) less 24 × 28 reply tokens less 150 margin = **856** tokens of new lines, ≤ 6 turns | **NEW** | `crates/agent/src/batch.rs:22-31`, `:44-61` (856 computed from these constants; the test `:124-127` only bounds it to 200-1000) |
| Remote: ≤ 30 turns, 6000 tokens | **NEW** | `crates/agent/src/batch.rs:33-35`, `:58-59` |
| Reply lines 8 for one turn, +4 per extra turn, ≤ 24; 28 reply tokens per line | **NEW** | `crates/agent/src/batch.rs:37-46`; `crates/agent/src/lib.rs:310-315`, `:1019-1031` |
| Token estimate: a CJK character = 1, three other non-space characters = 1 | NEW (prose "conservatively") | `crates/agent/src/batch.rs:64-80` |

## Board model

| Fact | Status | Source |
| --- | --- | --- |
| Local default Qwen3-4B-Instruct-2507 Q4_K_M (2 497 281 120 bytes); Qwen3.5-4B kept for images | SAME (now its own block) | `crates/models/src/lib.rs:103-130` |
| llama-server flags `-c 6144 -np 1 --jinja --cache-ram 1024`; on a GPU `-ngl auto --fit on -fa auto`, else `--device none -ngl 0` | SAME (flags now drawn/tabled) | `crates/agent/src/lib.rs:1303-1334` |
| iPad: same server built into the app (fork of llama.cpp, `alcyo-b11954-5`), args `-c 6144 --cache-ram 256 -ngl auto --fit on -fa on -ctk q8_0 -ctv q8_0`; needs 3 GB free; board model on iPads with 8 GB | SAME / NEW (args in table) | `crates/llama/src/lib.rs:1-9`; `crates/agent/src/lib.rs:1964-1973`; `.cargo/config.toml:14`; `crates/ui/i18n/en.ftl:381`; `docs/guide.md:20` |
| Desktop llama.cpp build `b11985`: Vulkan for Linux and Windows, Metal for macOS; Metal shaders retried without bfloat if refused | NEW (prose) | `crates/tools/src/fetch.rs:233-243`; `crates/agent/src/metal.rs:1-9` |
| iPad background: the local model may draw in the background only while a continued-processing task with background GPU access runs (iPadOS 26+); otherwise it stops and lines queue | NEW (prose) | `crates/ui/src/background_draw.rs:1-20`; `crates/ui/src/ipad_away.rs:1-8`; `crates/agent/src/lib.rs:2782-2786` |
| Local reply held to a GBNF grammar built from the board: `-` or 1..max_ops lines; refs are existing ids or a 「」 name of ≤ 20 (zh) / 48 (en) characters | **NEW** in figure ("R n2 「Ship Tuesday」", "1–8 lines") | `crates/board/src/graph.rs:1523-1526`, `:1569-1602`; `crates/agent/src/lib.rs:324-337` |
| English meeting: no Chinese characters, kana or Hangul except words of the meeting (≤ 64 listed) | NEW (prose) | `crates/board/src/graph.rs:1533-1560` |
| Temperature 0, thinking off, `cache_prompt` | NEW (table) | `crates/agent/src/lib.rs:336` |
| Remote: OpenAI-compatible or Anthropic API, presets DeepSeek first; same command lines, not grammar-held | SAME / CHANGED (Anthropic API new) | `crates/agent/src/remote.rs:13-67`; `crates/agent/src/lib.rs:316-331`; `crates/agent/src/tools.rs:14-22` |
| Command example `R n2 「…」` (replace a node's text) | NEW | `crates/agent/skills/board-layout/local-examples.json` (en examples) |

## Tidy (new block)

| Fact | Status | Source |
| --- | --- | --- |
| Tidy button, pass 1 by rule for every board and model: empty topics with nothing linked go; a point near word for word another's (likeness ≥ 0.9; under 8 letters only verbatim under the same parent) is folded into the earlier one | **NEW** | `crates/board/src/tidy.rs:1-12`, `:31-35`, `:73-74`; `crates/ui/src/app.rs:6270-6316` |
| Pass 2, local model: arranges notes by id under a grammar listing only existing ids; moves, merges (≤ 4 into one), adds headings (≤ 6 words); never retypes a note; part by part, cancellable | **NEW** | `crates/agent/src/arrange.rs:1-28`, `:135-163`, `:507-510`; `crates/agent/src/lib.rs:2113-2139` |
| Pass 2, remote model: whole-board rewrite (`consolidate`, `When::Asked`) | **NEW** | `crates/agent/src/lib.rs:2140-2143`; `crates/agent/src/consolidate.rs:469-485` |
| A local model is not asked while listening or importing: the rule pass is then the whole tidy | NEW (not drawn) | `crates/ui/src/app.rs:6303-6309` |
| Live consolidation is remote only: every 8 lines when piled up (topic > 7 points or depth ≥ 4), and at wrap-up; a local model never rewrites the board ("a local model never rewrites the board, as in the app") | **CHANGED** (12-02 FACTS said the board model rewrites when it piles up and at stop, for any model) | `crates/agent/src/consolidate.rs:372-394`, `:462-467` (`rewrites_boards`); `crates/agent/src/lib.rs:2068-2071`, `:2393-2402`, `:2412-2449` (`wrap_up`); `crates/tools/src/agent_eval.rs:520-521` |

## Latency strip

Kept as it was. `eval/asr/README.md` is unchanged since 12-02, so the sources stand: VAD cut +0.45 s
(`crates/audio/src/lib.rs:108`); final line ≈ 0.75 s (`eval/asr/README.md:109-112`); first draft ≈ 0.8 s (zh)
(commit 4891ef1; `eval/asr/README.md:130-133`). Board latency (turn hold plus model time) is not drawn.

## Could not confirm

- Slot count 8 is a run-time value from the model (`num_speakers()`).
- The 856-token local batch budget is computed from the constants; no test pins the exact value.
- "36 recorded meetings" for dropping local rewrites is the code comment's claim (`consolidate.rs:462-464`); I did not
  find the measurement itself.
- Whether a given iPad grants the background GPU task (iPadOS 26+, device-dependent) is decided at run time.
- `docs/models-and-privacy.md:7` says "falling back to the CPU where needed"; the code passes `--device none -ngl 0`
  only when no GPU device is picked. Not drawn.
- No measurement was run; every number comes from the code or eval notes above.
