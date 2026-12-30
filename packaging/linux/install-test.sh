#!/bin/sh
# install.sh into folders with awkward names, from a stand-in package: the launcher's Exec key must name the program
# by the Desktop Entry Specification's rules, and uninstalling must leave nothing. No root, nothing downloaded.
#   sh packaging/linux/install-test.sh
set -eu
src=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
pkg="$tmp/pkg"
mkdir -p "$pkg/bin" "$pkg/lib/alcyo" "$pkg/share/licenses/alcyo"
printf '#!/bin/sh\nexit 0\n' > "$pkg/bin/alcyo"
chmod 755 "$pkg/bin/alcyo"
: > "$pkg/share/app.alcyo.board.png"
: > "$pkg/share/licenses/alcyo/LICENSE"
echo 0.0.0-test > "$pkg/VERSION"
cp "$src/install.sh" "$pkg/install.sh"
cp "$src/app.alcyo.board.desktop.in" "$pkg/share/app.alcyo.board.desktop.in"

fail=0
# The folder under $tmp, then the Exec value expected, as written in the file.
check() {
    prefix="$tmp/$1"
    PREFIX=$prefix sh "$pkg/install.sh" >/dev/null
    file="$prefix/share/applications/app.alcyo.board.desktop"
    got=$(sed -n 's/^Exec=//p' "$file")
    want=$(printf '%s' "$2" | sed "s|@|$tmp|")
    [ "$got" = "$want" ] || { echo "$1: Exec=$got, wanted $want" >&2; fail=1; }
    grep -qx 'X-AppVersion=0.0.0-test' "$file" || { echo "$1: no version" >&2; fail=1; }
    [ "$(grep -cv '^Exec=\|^X-AppVersion=' "$file")" = "$(grep -cv '^Exec=\|^X-AppVersion=' "$src/app.alcyo.board.desktop.in")" ] || { echo "$1: other lines changed" >&2; fail=1; }
    # Where GLib is at hand, read as a launcher reads it: one argument, the program itself, or env and it when the
    # path has a % (GLib turns %% in an argument back into %).
    if python3 -W ignore -c 'import gi; gi.require_version("Gio", "2.0")' 2>/dev/null; then
        python3 -I -W ignore - "$file" "$prefix/bin/alcyo" <<'PY' || { echo "$1: GLib reads it otherwise" >&2; fail=1; }
import sys, gi
gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib
info = Gio.DesktopAppInfo.new_from_filename(sys.argv[1])
assert info is not None, "no app info"
ok, argv = GLib.shell_parse_argv(info.get_commandline())
argv = [a.replace("%%", "%") for a in argv]
want = [sys.argv[2]] if "%" not in sys.argv[2] else ["/usr/bin/env", "--", sys.argv[2]]
assert argv == want, argv
PY
    fi
    PREFIX=$prefix sh "$pkg/install.sh" --uninstall </dev/null >/dev/null
    # The launcher's own caches (update-desktop-database) are the folder's, not Alcyo's.
    left=$(find "$prefix" -type f ! -name '*.cache')
    [ -z "$left" ] || { echo "$1: left behind: $left" >&2; fail=1; }
}
check plain '@/plain/bin/alcyo'
check 'Alcyo 会议' '"@/Alcyo 会议/bin/alcyo"'
check 'a"b$c\d`e' '"@/a\\"b\\$c\\\\d\\`e/bin/alcyo"'
check "it's" "\"@/it's/bin/alcyo\""
check 'x&y|z' '"@/x&y|z/bin/alcyo"'
check 'p%f' '/usr/bin/env -- @/p%%f/bin/alcyo'
check '100% (b)' '/usr/bin/env -- "@/100%% (b)/bin/alcyo"'
check 'a%b%c 100%%' '/usr/bin/env -- "@/a%%b%%c 100%%%%/bin/alcyo"'
check '联调 50%' '/usr/bin/env -- "@/联调 50%%/bin/alcyo"'
# A line break cannot be put in the key: refused, nothing written.
if PREFIX="$tmp/line
break" sh "$pkg/install.sh" >/dev/null 2>&1; then echo "a line break was taken" >&2; fail=1; fi
[ -e "$tmp/line
break" ] && { echo "a line break left files" >&2; fail=1; }

# Uninstall / purge data-retention behavior with isolated XDG dirs.
setup_data() {
    d="$1"
    mkdir -p "$d/data/models/voice" "$d/data/shader-cache" "$d/data/search" "$d/data/logs" "$d/data/meetings" "$d/config" "$d/cache"
    : > "$d/data/models/model.gguf"
    : > "$d/data/models/voice/pack.bin"
    : > "$d/data/shader-cache/entry"
    : > "$d/data/search/index"
    : > "$d/data/logs/app.log"
    : > "$d/data/meetings/m1.json"
    : > "$d/data/people.json"
    : > "$d/config/settings.json"
    : > "$d/cache/tmp"
}

# Non-interactive --uninstall keeps everything under data/config/cache.
base="$tmp/uninstall-keep"
mkdir -p "$base/xdg-cache/app.alcyo.board"
: > "$base/xdg-cache/app.alcyo.board/c"
setup_data "$base"
PREFIX="$base/prefix" sh "$pkg/install.sh" >/dev/null
HOME="$base/home" ALCYO_DATA="$base/data" ALCYO_CONFIG="$base/config" XDG_CACHE_HOME="$base/xdg-cache" \
    PREFIX="$base/prefix" sh "$pkg/install.sh" --uninstall </dev/null >/dev/null
[ -f "$base/data/models/model.gguf" ] && [ -f "$base/data/meetings/m1.json" ] && [ -f "$base/config/settings.json" ] && [ -f "$base/xdg-cache/app.alcyo.board/c" ] \
    || { echo "uninstall-keep removed data unexpectedly" >&2; fail=1; }

# Interactive prompt answered 'n' keeps models and caches.
base="$tmp/uninstall-no"
mkdir -p "$base/xdg-cache/app.alcyo.board"
: > "$base/xdg-cache/app.alcyo.board/c"
setup_data "$base"
PREFIX="$base/prefix" sh "$pkg/install.sh" >/dev/null
printf 'n\n' | ALCYO_UNINSTALL_PROMPT=1 HOME="$base/home" ALCYO_DATA="$base/data" ALCYO_CONFIG="$base/config" XDG_CACHE_HOME="$base/xdg-cache" \
    PREFIX="$base/prefix" sh "$pkg/install.sh" --uninstall >/dev/null
[ -f "$base/data/models/model.gguf" ] && [ -f "$base/data/shader-cache/entry" ] && [ -f "$base/data/meetings/m1.json" ] \
    || { echo "uninstall-no removed data unexpectedly" >&2; fail=1; }

# Interactive prompt answered 'y' removes models/caches/logs/search while keeping meetings, people, and config.
base="$tmp/uninstall-yes"
mkdir -p "$base/xdg-cache/app.alcyo.board"
: > "$base/xdg-cache/app.alcyo.board/c"
setup_data "$base"
PREFIX="$base/prefix" sh "$pkg/install.sh" >/dev/null
printf 'y\n' | ALCYO_UNINSTALL_PROMPT=1 HOME="$base/home" ALCYO_DATA="$base/data" ALCYO_CONFIG="$base/config" XDG_CACHE_HOME="$base/xdg-cache" \
    PREFIX="$base/prefix" sh "$pkg/install.sh" --uninstall >/dev/null
for gone in "$base/data/models" "$base/data/shader-cache" "$base/data/search" "$base/data/logs" "$base/xdg-cache/app.alcyo.board"; do
    [ ! -e "$gone" ] || { echo "uninstall-yes left $gone" >&2; fail=1; }
done
[ -f "$base/data/meetings/m1.json" ] && [ -f "$base/data/people.json" ] && [ -f "$base/config/settings.json" ] \
    || { echo "uninstall-yes removed meetings/config unexpectedly" >&2; fail=1; }

# --purge removes the app and all data/config/cache directories.
base="$tmp/uninstall-purge"
mkdir -p "$base/xdg-cache/app.alcyo.board"
: > "$base/xdg-cache/app.alcyo.board/c"
setup_data "$base"
PREFIX="$base/prefix" sh "$pkg/install.sh" >/dev/null
HOME="$base/home" ALCYO_DATA="$base/data" ALCYO_CONFIG="$base/config" XDG_CACHE_HOME="$base/xdg-cache" \
    PREFIX="$base/prefix" sh "$pkg/install.sh" --purge >/dev/null
for gone in "$base/data" "$base/config" "$base/xdg-cache/app.alcyo.board" "$base/prefix/bin/alcyo"; do
    [ ! -e "$gone" ] || { echo "purge left $gone" >&2; fail=1; }
done

[ $fail = 0 ] && echo "linux install ok"
exit $fail
