"""Reads a GGUF file's metadata (header key-values only, no tensors): its chat template and architecture.

    python3 -I eval/bench/gguf_meta.py <file.gguf> [<key>...]

Prints the keys asked for (default: general.architecture, general.name, tokenizer.chat_template) as JSON.
"""

import json
import struct
import sys

SIZES = {0: 1, 1: 1, 2: 2, 3: 2, 4: 4, 5: 4, 6: 4, 7: 1, 10: 8, 11: 8, 12: 8}
FMT = {0: "<B", 1: "<b", 2: "<H", 3: "<h", 4: "<I", 5: "<i", 6: "<f", 7: "<?", 10: "<Q", 11: "<q", 12: "<d"}


def read(path: str) -> dict:
    out = {}
    with open(path, "rb") as f:
        if f.read(4) != b"GGUF":
            raise ValueError(f"{path} is not GGUF")
        _version, _tensors, kvs = struct.unpack("<IQQ", f.read(20))

        def string():
            (n,) = struct.unpack("<Q", f.read(8))
            return f.read(n).decode("utf-8", "replace")

        def value(t):
            if t == 8:
                return string()
            if t == 9:
                (et,) = struct.unpack("<I", f.read(4))
                (n,) = struct.unpack("<Q", f.read(8))
                if et in SIZES:
                    f.seek(SIZES[et] * n, 1)
                    return f"<array of {n}>"
                return [value(et) for _ in range(n)] if n < 64 else [value(et) for _ in range(n)][:0] or f"<array of {n}>"
            return struct.unpack(FMT[t], f.read(SIZES[t]))[0]

        for _ in range(kvs):
            key = string()
            (t,) = struct.unpack("<I", f.read(4))
            out[key] = value(t)
    return out


if __name__ == "__main__":
    a = sys.argv[1:]
    if not a:
        sys.exit(__doc__)
    meta = read(a[0])
    keys = a[1:] or ["general.architecture", "general.name", "tokenizer.chat_template"]
    print(json.dumps({k: meta.get(k) for k in keys}, ensure_ascii=False, indent=1))
