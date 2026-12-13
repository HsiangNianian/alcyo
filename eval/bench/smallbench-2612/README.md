# Small-model board benchmark, December 2026: run scripts

The scripts that ran the grid behind `eval/reports/small-models-2612/`, as they ran (paths under
`~/.cache/alcyo-bench` and `~/.cache/alcyo-smallbench-tmp`).

- `grid.sh` (with `grid.tsv`): plan A, one setting after another; fetches each model just in time
  (`fetch-model.sh`: pinned revision, SHA-256 checked) and frees disk from finished ones.
- `run-setting.sh`: one setting: llama-server with the app's flags, `relay.py` in front, `alcyo-tools agent-eval`
  on each case set, then `tidy-eval`; logs GPU START/STOP.
- `env/<setting>`: sourced before a setting (Gemma 4's thinking tags).
- `watchdog.sh <hours>`: stops a setting that runs past the limit and records it as stopped early.
- `serve.sh`: the board model as the app serves it, for the pilot.

Raw outputs, the manifest and the cases are in `~/.cache/alcyo-bench/runs/small-models-2612/`.
