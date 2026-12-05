"""The widget extension's strings, from the app's: the `widget-` messages of crates/ui/i18n/*.ftl written as
<language>.lproj/Localizable.strings under the given folder, which package.sh copies into the extension. Its Swift
names them by id (Text("widget-paused")); English stands in for any a language lacks, as in the app.

Usage: python3 -I strings.py <root of the checkout> <output folder>

`cargo test -p alcyo-ui i18n` checks that each is one plain line and that every one the Swift names is there.
"""

import pathlib
import sys

# The app's language codes (LANGUAGES in crates/ui/src/i18n.rs) are iOS's own.
LANGUAGES = ["en", "zh-Hans", "zh-Hant", "ja", "ko", "es", "fr", "de", "pt", "ru", "it"]


def messages(path):
    found = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.startswith("widget-"):
            continue
        key, sep, text = line.partition(" = ")
        if not sep or not text.strip() or "{" in text:
            sys.exit(f"{path}: {line!r}: a widget message is one plain line, `widget-id = text`")
        found[key.strip()] = text.strip()
    return found


def quoted(text):
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'


def main():
    root, out = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
    i18n = root / "crates/ui/i18n"
    english = messages(i18n / "en.ftl")
    if not english:
        sys.exit("en.ftl has no widget- messages")
    for code in LANGUAGES:
        own = messages(i18n / f"{code}.ftl")
        unknown = sorted(set(own) - set(english))
        if unknown:
            sys.exit(f"{code}.ftl: not in en.ftl: {unknown}")
        lines = [f"{quoted(key)} = {quoted(own.get(key, text))};" for key, text in sorted(english.items())]
        folder = out / f"{code}.lproj"
        folder.mkdir(parents=True, exist_ok=True)
        # UTF-8 is read as well as UTF-16, and plutil checks it below in package.sh.
        (folder / "Localizable.strings").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"widget strings: {len(english)} messages in {len(LANGUAGES)} languages")


main()
