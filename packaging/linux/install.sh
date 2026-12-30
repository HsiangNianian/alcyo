#!/bin/sh
# Install Alcyo from this package, or remove it again.
#
#   ./install.sh                  # into ~/.local, no root needed
#   ./install.sh --uninstall      # removes the app; asks whether to remove models and caches
#   ./install.sh --purge          # removes the app and all data, models, and caches
#   sudo PREFIX=/usr/local ./install.sh
set -eu

here=$(cd "$(dirname "$0")" && pwd)
PREFIX=${PREFIX:-"$HOME/.local"}
BINDIR="$PREFIX/bin"
LIBDIR="$PREFIX/lib/alcyo"
APPDIR="$PREFIX/share/applications"
ICONDIR="$PREFIX/share/icons/hicolor/256x256/apps"
LICENSEDIR="$PREFIX/share/licenses/alcyo"

# The program's path as the launcher's Exec key holds it (Desktop Entry Specification, "The Exec key"): left as
# it is when plain; in double quotes when it holds a space or another reserved character, with ", `, $ and \
# escaped inside; % doubled, as % starts a field code; and every \ doubled again, as a string value's own escape.
desktop_exec() {
    case $1 in *'
'*) echo "The launcher cannot hold a path with a line break: $1" >&2; return 1 ;; esac
    case $1 in
        *[\ \	\"\'\\\>\<\~\|\&\;\$\*\?\#\(\)\`]*) quoted="\"$(printf '%s\n' "$1" | sed 's/[\\"`$]/\\&/g')\"" ;;
        *) quoted=$1 ;;
    esac
    # GLib looks for the program as Exec names it, %% and all, and finds none: env starts it instead, from an
    # argument where GLib does turn %% back into %. A plain path is started directly, as before.
    case $1 in *%*) quoted="/usr/bin/env -- $quoted" ;; esac
    printf '%s\n' "$quoted" | sed -e 's/%/%%/g' -e 's/\\/\\\\/g'
}

refresh() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$APPDIR" >/dev/null 2>&1 || true
    fi
}

DATA_DIR="${ALCYO_DATA:-${XDG_DATA_HOME:-$HOME/.local/share}/app.alcyo.board}"
CONFIG_DIR="${ALCYO_CONFIG:-${XDG_CONFIG_HOME:-$HOME/.config}/app.alcyo.board}"
CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/app.alcyo.board"

remove_app() {
    rm -f "$BINDIR/alcyo" "$APPDIR/app.alcyo.board.desktop" "$ICONDIR/app.alcyo.board.png"
    rm -rf "$LIBDIR" "$LICENSEDIR"
    refresh
}

if [ "${1:-}" = "--purge" ] || { [ "${1:-}" = "--uninstall" ] && [ "${2:-}" = "--purge" ]; }; then
    remove_app
    rm -rf "$DATA_DIR" "$CONFIG_DIR" "$CACHE_DIR"
    echo "Removed Alcyo from $PREFIX and purged all Alcyo data, models, and caches."
    exit 0
fi

if [ "${1:-}" = "--uninstall" ]; then
    remove_app
    if [ -t 0 ] || [ "${ALCYO_UNINSTALL_PROMPT:-}" = "1" ]; then
        printf "Also remove downloaded models and caches? Your meetings will be kept. [y/N] "
        IFS= read -r answer || answer=""
        case $answer in
            y|Y|yes|YES)
                rm -rf "$DATA_DIR/models" "$DATA_DIR/shader-cache" "$DATA_DIR/search" "$DATA_DIR/logs" "$CACHE_DIR"
                echo "Removed Alcyo from $PREFIX, along with downloaded models and caches. Your meetings were kept."
                exit 0
                ;;
        esac
    fi
    echo "Removed Alcyo from $PREFIX. Your meetings and models were kept."
    exit 0
fi

# Before anything is put in place, so a path the launcher cannot hold leaves nothing half done.
exec_line=$(desktop_exec "$BINDIR/alcyo")
install -d "$BINDIR" "$APPDIR" "$ICONDIR" "$PREFIX/lib" "$LICENSEDIR"
# Replace the resources whole, so nothing from an older version lingers.
rm -rf "$LIBDIR"
cp -r "$here/lib/alcyo" "$LIBDIR"
install -m755 "$here/bin/alcyo" "$BINDIR/alcyo"
install -m644 "$here/share/app.alcyo.board.png" "$ICONDIR/app.alcyo.board.png"
cp "$here"/share/licenses/alcyo/* "$LICENSEDIR/"
version=$(cat "$here/VERSION")
# Line by line, not sed: the folder's name is put in as it is, whatever it holds.
while IFS= read -r line || [ -n "$line" ]; do
    case $line in
        Exec=@BINDIR@/alcyo) printf 'Exec=%s\n' "$exec_line" ;;
        X-AppVersion=@VERSION@) printf 'X-AppVersion=%s\n' "$version" ;;
        *) printf '%s\n' "$line" ;;
    esac
done < "$here/share/app.alcyo.board.desktop.in" > "$APPDIR/app.alcyo.board.desktop"
chmod 644 "$APPDIR/app.alcyo.board.desktop"
refresh

"$BINDIR/alcyo" --self-check >/dev/null
echo "Installed Alcyo $(cat "$here/VERSION") to $PREFIX."
case ":$PATH:" in
    *":$BINDIR:"*) ;;
    *) echo "$BINDIR is not on your PATH. The app is in your launcher; to use the command, add it to PATH." ;;
esac
