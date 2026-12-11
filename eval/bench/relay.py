"""Sits between alcyo-tools and a llama-server, to run the board model with thinking on and to note every request.

    python3 -I eval/bench/relay.py <listen port> <llama-server url> <log.jsonl> [--think] [--tags <open>,<close>]

The app asks a local model with thinking off (`enable_thinking: false`) and holds its reply to a grammar of
board commands. With --think every chat request is changed as a thinking setting needs it:

- `chat_template_kwargs.enable_thinking` is set to true;
- the grammar is wrapped so a thought may come first: `root ::= think board`, where the thought is any text up
  to the closing tag (`</think>` unless --tags says otherwise), the opening tag being optional because some
  templates open the thought themselves. Without the wrap the grammar would hold the thought too, and the model
  writes board commands as its thought;
- `max_tokens` gets the thinking budget on top (`LLAMA_ARG_THINK_BUDGET`, as llama-server's own
  `--reasoning-budget`, which ends a thought that runs longer by writing the closing tag).

Without --think requests pass through unchanged. Either way each request is logged as one JSON line: when, how
long, llama-server's own timings (prompt and generated tokens and their milliseconds), the finish reason, the
HTTP status or error, and the thought's length in characters and tokens (counted with the server's /tokenize).
GET requests (/health, /props) pass through. Every request body, exactly as the pipeline sent it, goes to
<log>.bodies.jsonl (with --think also the body as changed here, under "sent_as"): what the supplement prints.
"""

import hashlib
import json
import os
import re
import sys
import threading
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

LOCK = threading.Lock()


def wrap_grammar(grammar: str, open_tag: str, close_tag: str) -> str:
    """The board grammar with an optional thought before it. The thought may not contain the start of the closing
    tag, so it ends exactly where the tag is written."""
    body = re.sub(r"(?m)^root\s*::=", "alcyo-board ::=", grammar, count=1)
    lit = lambda s: json.dumps(s, ensure_ascii=False)
    first, rest = close_tag[0], close_tag[1]
    thought = f'([^{re.escape(first)}] | {lit(first)} [^{re.escape(rest)}])*'
    return f'root ::= think alcyo-board\nthink ::= {lit(open_tag)}? {thought} {lit(close_tag)} [ \\n]*\n' + body


class Relay(BaseHTTPRequestHandler):
    upstream = ""
    log_path = ""
    bodies_path = ""
    think = False
    tags = ("<think>", "</think>")
    budget = 0

    def log_message(self, *_):
        pass

    def forward(self, method: str, body: bytes | None, timeout: float):
        req = urllib.request.Request(self.upstream + self.path, data=body, method=method, headers={"Content-Type": "application/json"})
        try:
            with urllib.request.urlopen(req, timeout=timeout) as r:
                return r.status, r.read()
        except urllib.error.HTTPError as e:
            return e.code, e.read()

    def reply(self, status: int, data: bytes):
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        try:
            status, data = self.forward("GET", None, 30)
        except Exception as e:  # noqa: BLE001 - the caller sees a 502 and tries again, as with a server down
            status, data = 502, json.dumps({"error": str(e)}).encode()
        self.reply(status, data)

    def do_POST(self):
        raw = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        entry = {"t": time.time(), "path": self.path}
        try:
            body = json.loads(raw)
        except ValueError:
            body = None
        # The request exactly as the pipeline sent it, before any change here, for the supplement.
        entry["body_sha256"] = hashlib.sha256(raw).hexdigest()
        with LOCK, open(self.bodies_path, "a") as f:
            f.write(json.dumps({"t": entry["t"], "sha256": entry["body_sha256"], "body": body if body is not None else raw.decode("utf-8", "replace")}, ensure_ascii=False) + "\n")
        if isinstance(body, dict) and self.path.endswith("/chat/completions"):
            entry["grammar"] = "grammar" in body
            entry["max_tokens"] = body.get("max_tokens")
            if self.think:
                body.setdefault("chat_template_kwargs", {})["enable_thinking"] = True
                if body.get("grammar"):
                    body["grammar"] = wrap_grammar(body["grammar"], *self.tags)
                if body.get("max_tokens"):
                    body["max_tokens"] = int(body["max_tokens"]) + self.budget
            if self.think:
                with LOCK, open(self.bodies_path, "a") as f:
                    f.write(json.dumps({"t": entry["t"], "sha256": entry["body_sha256"], "sent_as": body}, ensure_ascii=False) + "\n")
            raw = json.dumps(body, ensure_ascii=False).encode()
        started = time.time()
        try:
            status, data = self.forward("POST", raw, 900)
        except Exception as e:  # noqa: BLE001
            status, data = 504, json.dumps({"error": {"message": f"relay: {e}"}}).encode()
        entry["ms"] = round((time.time() - started) * 1000)
        entry["status"] = status
        try:
            d = json.loads(data)
            if status != 200:
                entry["error"] = str(d.get("error", d))[:400]
            else:
                ch = (d.get("choices") or [{}])[0]
                msg = ch.get("message") or {}
                entry["finish"] = ch.get("finish_reason")
                entry["timings"] = {k: d.get("timings", {}).get(k) for k in ("cache_n", "prompt_n", "prompt_ms", "predicted_n", "predicted_ms")}
                thought = msg.get("reasoning_content") or ""
                content = msg.get("content") or ""
                # A thought the server did not take apart (no reasoning parser for the template) is still a thought.
                if not thought and self.tags[1] in content:
                    thought = content.split(self.tags[1], 1)[0]
                entry["thought_chars"] = len(thought)
                entry["content_chars"] = len(content)
                if thought:
                    try:
                        _, tok = self.forward_tokenize(thought)
                        entry["thought_tokens"] = tok
                    except Exception:  # noqa: BLE001
                        entry["thought_tokens"] = None
        except ValueError:
            entry["error"] = data[:400].decode("utf-8", "replace")
        with LOCK, open(self.log_path, "a") as f:
            f.write(json.dumps(entry, ensure_ascii=False) + "\n")
        self.reply(status, data)

    def forward_tokenize(self, text: str):
        req = urllib.request.Request(self.upstream + "/tokenize", data=json.dumps({"content": text}).encode(), headers={"Content-Type": "application/json"})
        with urllib.request.urlopen(req, timeout=60) as r:
            return r.status, len(json.load(r).get("tokens", []))


def main() -> None:
    a = sys.argv[1:]
    if len(a) < 3:
        sys.exit(__doc__)
    port, Relay.upstream, Relay.log_path = int(a[0]), a[1].rstrip("/"), a[2]
    Relay.bodies_path = re.sub(r"\.jsonl$", "", a[2]) + ".bodies.jsonl"
    Relay.think = "--think" in a
    if "--tags" in a:
        Relay.tags = tuple(a[a.index("--tags") + 1].split(",", 1))
    Relay.budget = int(os.environ.get("LLAMA_ARG_THINK_BUDGET", "0")) if Relay.think else 0
    ThreadingHTTPServer(("127.0.0.1", port), Relay).serve_forever()


if __name__ == "__main__":
    main()
