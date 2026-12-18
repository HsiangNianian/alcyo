#!/bin/sh
# Install Alcyo from this package, or remove it again.
#
#   ./install.sh                  # into ~/.local, no root needed
#   ./install.sh --uninstall      # removes the app; your meetings and models stay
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
    printf '%s\n' "$quoted" | sed -e 's/%/%%/g' -e 's/\\/\\\\/g'
}

refresh() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$APPDIR" >/dev/null 2>&1 || true
    fi
}

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$BINDIR/alcyo" "$APPDIR/app.alcyo.board.desktop" "$ICONDIR/app.alcyo.board.png"
    rm -rf "$LIBDIR" "$LICENSEDIR"
    refresh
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
case $BINDIR in
    # Written as the specification says (%%), which GLib 2.90 looks for as it stands, without the program's real %.
    *%*) echo "The folder's name has a %: launchers built on GLib (GNOME and others) may not list Alcyo. $BINDIR/alcyo runs it." ;;
esac
refresh

"$BINDIR/alcyo" --self-check >/dev/null
echo "Installed Alcyo $(cat "$here/VERSION") to $PREFIX."
case ":$PATH:" in
    *":$BINDIR:"*) ;;
    *) echo "$BINDIR is not on your PATH. The app is in your launcher; to use the command, add it to PATH." ;;
esac
