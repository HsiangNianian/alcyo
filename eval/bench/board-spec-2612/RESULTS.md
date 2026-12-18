# Board spec, December 2026: where the boards stand against the agreed board

The target (agreed 2026-12-17, mockup `ideal-board-1217`): a strip across the top whose columns the scene chooses, the
topics below, about 15 to 40 points, statements not quotes, no small talk, no repeats, nothing made up. This measures
the boards Qwen3-4B-Instruct-2507 (Q4_K_M, thinking off) draws live with the new prompt (#463) and the dedupe guard
as now shipped (#462), before and after the new Tidy (#464), on AMI test (reference transcripts, 12 meetings) and the
two AliMeeting meetings as heard; ES2004c again in the Engineering scene and R8009_M8026 in the Team scene. "Old
prompt" is the embed-2612 run C′ (same model and guard, the prompt before #463, the Tidy before #464). Coverage is
against hand-written ideal boards (`eval/ideal-boards/`), by cosine under Qwen3-Embedding-0.6B. No remote model is
asked anywhere. How to run: `eval/bench/board-spec-2612/README.md`.

## Shape

| Variant | Meetings | Points (mean / median) | In 15-40 | Small talk | Quotes | In strip | With a strip |
|---|---:|---:|---:|---:|---:|---:|---:|
| EN old prompt, live | 12 | 172.3 / 177.0 | 0 | 0.1% | 2.7% | 0.0% | 0 |
| EN old prompt, old Tidy | 12 | 171.9 / 176.5 | 0 | 0.1% | 2.7% | 0.0% | 0 |
| EN live | 12 | 170.8 / 176.5 | 0 | 0.0% | 3.8% | 0.0% | 0 |
| EN Tidy without strip | 12 | 170.1 / 176.5 | 0 | 0.0% | 3.8% | 0.0% | 0 |
| EN Tidy | 12 | 170.1 / 176.5 | 0 | 0.0% | 3.8% | 17.8% | 8 |
| ZH old prompt, live | 2 | 242 / 242.0 | 0 | 0.2% | 0.4% | 0.0% | 0 |
| ZH old prompt, old Tidy | 2 | 242.5 / 242.5 | 0 | 0.2% | 0.4% | 0.0% | 0 |
| ZH live | 2 | 230 / 230.0 | 0 | 0.0% | 0.7% | 0.0% | 0 |
| ZH Tidy without strip | 2 | 229.5 / 229.5 | 0 | 0.0% | 0.7% | 0.0% | 0 |
| ZH Tidy | 2 | 228 / 228.0 | 0 | 0.0% | 0.7% | 21.9% | 2 |
| Eng live | 1 | 255 / 255 | 0 | 0.0% | 2.7% | 0.0% | 0 |
| Eng Tidy | 1 | 251 / 251 | 0 | 0.0% | 2.8% | 25.9% | 1 |
| Team live | 1 | 482 / 482 | 0 | 0.2% | 0.0% | 0.0% | 0 |
| Team Tidy | 1 | 480 / 480 | 0 | 0.2% | 0.0% | 8.5% | 1 |

Points: everything but topics. Small talk and quotes by rule (`alcyo-tools board-shape`). In strip: the share of
points in a strip column; with a strip: meetings whose tidied board has one (an English meeting where nothing is
decided, open, a task or a figure gets none, as agreed).

What Tidy moved into the strip (and dropped as small talk) per set: EN 77 (decided 15, to do 8, open 33, given 21;
0 dropped); ZH 66 (13 / 22 / 17 / 14; 3 dropped); Eng 22 (decision 3, open 16, actions 3); Team 6 (blockers 4,
milestones 2). About 16 s a meeting for the local model on EN, 40-55 s on the long Chinese and scene runs.

## Coverage against the ideal boards

| Variant | Meeting | Points | Ideal items | Covered @0.70 | Covered @0.80 | On target @0.70 | On target @0.80 | Strip covered @0.70 | Strip covered @0.80 |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| EN old prompt, live | ES2004a | 104 | 25 | 52% | 28% | 16% | 7% | 0% | 0% |
| EN old prompt, live | ES2004c | 229 | 38 | 55% | 8% | 14% | 1% | 0% | 0% |
| EN old prompt, old Tidy | ES2004a | 104 | 25 | 52% | 28% | 16% | 7% | 0% | 0% |
| EN old prompt, old Tidy | ES2004c | 229 | 38 | 55% | 8% | 14% | 1% | 0% | 0% |
| EN live | ES2004a | 111 | 25 | 56% | 16% | 14% | 4% | 0% | 0% |
| EN live | ES2004c | 183 | 38 | 34% | 5% | 11% | 2% | 0% | 0% |
| EN Tidy without strip | ES2004a | 111 | 25 | 56% | 16% | 14% | 4% | 0% | 0% |
| EN Tidy without strip | ES2004c | 183 | 38 | 34% | 5% | 11% | 2% | 0% | 0% |
| EN Tidy | ES2004a | 111 | 25 | 56% | 16% | 14% | 4% | 0% | 0% |
| EN Tidy | ES2004c | 183 | 38 | 34% | 5% | 11% | 2% | 0% | 0% |
| ZH old prompt, live | R8009_M8026 | 246 | 49 | 80% | 35% | 35% | 9% | 0% | 0% |
| ZH old prompt, old Tidy | R8009_M8026 | 246 | 49 | 80% | 35% | 35% | 9% | 0% | 0% |
| ZH live | R8009_M8026 | 260 | 49 | 84% | 39% | 34% | 10% | 0% | 0% |
| ZH Tidy without strip | R8009_M8026 | 259 | 49 | 84% | 39% | 34% | 10% | 0% | 0% |
| ZH Tidy | R8009_M8026 | 257 | 49 | 84% | 39% | 35% | 10% | 16% | 6% |
| Eng live | ES2004c | 255 | 38 | 58% | 11% | 17% | 2% | 0% | 0% |
| Eng Tidy | ES2004c | 251 | 38 | 58% | 11% | 17% | 2% | 7% | 0% |
| Team live | R8009_M8026 | 482 | 47 | 87% | 49% | 26% | 7% | 0% | 0% |
| Team Tidy | R8009_M8026 | 480 | 47 | 87% | 49% | 26% | 7% | 0% | 0% |

Covered: the share of the ideal board's items some point says. On target: the share of points that say some ideal item.
Strip covered: of the ideal's decided / to-do / open / given items, the share said by a point in the strip column of
the same role (Team's blocker and milestone items are not counted yet).

## Reading

- **Tidy now gives the board its shape, not its size.** The strip appears on 8 of 12 English meetings and both Chinese
  ones, and holds 9-26% of the points; on R8009_M8026 it brings 16% of the ideal's strip items to the right column
  (from 0). Nothing is lost: coverage stays where the live board had it (ES2004c 34%, R8009_M8026 84% at 0.70).
- **No board is near 15-40 points.** The live board writes 170 (English) to 230-480 (Chinese, Team) points, and the
  constrained Tidy only moves, drops small talk and merges near-identical notes: it removed 0-5 points a meeting. The
  first version, which let the model's "small talk" stand for any short note, dropped real points ("由A牵头，先推进招聘")
  and put tasks under Blockers; now a dropped note needs words of small talk, a blocker words of something holding
  work up, a milestone a time. Getting to 15-40 needs the live board to write less, or a summarising pass, which the
  4B model did badly when free (v5c merged opposing options).
- **Small talk and quotes are already rare** (≤0.2% and ≤4% of points), so dropping is not where the size is.
- **The new prompt alone** changed little on English (172 → 171 points, ES2004c's coverage fell 55% → 34% on this run)
  and helped a little on Chinese (80% → 84%). The Engineering scene on ES2004c wrote more and covered more (58%).
- The sorting is still weak where the markers are: "Plastic, okay" went to Actions, many open questions are the
  meeting's own ("Do users look at themselves?"). Placement is held to what each note's markers and words allow, so
  the errors are of placement, not of content.

Rendered boards (before, Tidy without the strip, Tidy; ES2004a, ES2004c, R8009_M8026, and the Eng and Team scenes)
are drawn with `alcyo-tools board-svg` beside the mockup (kept outside the repository), page `tidied.html`.
