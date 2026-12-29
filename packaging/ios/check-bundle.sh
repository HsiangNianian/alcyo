#!/bin/sh
# Check what the iPad app holds and, when signed, how: the widget extension in its place and in step with the app,
# the App Intents metadata of both, the strings tables, and each signature with its entitlements.
#   SIGNED=1 packaging/ios/check-bundle.sh target/package/alcyo-<version>-ipados.ipa
# package.sh runs it on every build, before an upload; CI prints it as a step of its own too.
set -eu

ipa="$1"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
unzip -q "$ipa" -d "$work"
app="$work/Payload/Alcyo.app"
appex="$app/PlugIns/AlcyoWidgets.appex"
failed=0
fail() { echo "::error::$*"; failed=1; }
get() { /usr/libexec/PlistBuddy -c "Print :$2" "$1/Info.plist" 2>/dev/null || true; }

[ -d "$appex" ] || { echo "::error::no PlugIns/AlcyoWidgets.appex in the app"; exit 1; }
[ ! -e "$app/Frameworks/pdfium.framework" ] || fail "unexpected legacy pdfium.framework in Frameworks"
echo "--- the app's top level, and the extension's"
ls "$app"
ls -R "$appex" | head -40

[ "$(get "$app" CFBundleIdentifier)" = app.alcyo.board ] || fail "the app is not app.alcyo.board"
[ "$(get "$app" NSSupportsLiveActivities)" = true ] || fail "the app's Info.plist lacks NSSupportsLiveActivities"
[ "$(get "$appex" CFBundleIdentifier)" = app.alcyo.board.widgets ] || fail "the extension is $(get "$appex" CFBundleIdentifier), not app.alcyo.board.widgets"
[ "$(get "$appex" NSExtension:NSExtensionPointIdentifier)" = com.apple.widgetkit-extension ] || fail "the extension is not a WidgetKit one"
[ "$(get "$appex" CFBundlePackageType)" = "XPC!" ] || fail "the extension's package type is $(get "$appex" CFBundlePackageType)"
for key in CFBundleShortVersionString CFBundleVersion MinimumOSVersion DTPlatformName; do
  [ "$(get "$app" $key)" = "$(get "$appex" $key)" ] || fail "$key: the app's is $(get "$app" $key), the extension's $(get "$appex" $key)"
done
echo "app $(get "$app" CFBundleShortVersionString) ($(get "$app" CFBundleVersion)), extension $(get "$appex" CFBundleShortVersionString) ($(get "$appex" CFBundleVersion)), iPadOS $(get "$appex" MinimumOSVersion)+"
executable="$appex/$(get "$appex" CFBundleExecutable)"
[ -f "$executable" ] && [ -x "$executable" ] || fail "the extension's program is missing or not executable"
echo "extension program: $(lipo -archs "$executable" 2>/dev/null || file -b "$executable")"

# The metadata the system reads the intents from: the extension's, made with it, and the app's, made by the host
# app from the same Swift. The program must carry the types it names (by name: they are kept in its metadata).
for bundle in "$app" "$appex"; do
  [ -d "$bundle/Metadata.appintents" ] || fail "no Metadata.appintents in $(basename "$bundle")"
done
for intent in PauseListeningIntent ResumeListeningIntent StopListeningIntent ListenToggleIntent; do
  grep -rqa "$intent" "$app/Metadata.appintents" || fail "the app's App Intents metadata does not name $intent"
  grep -qa "$intent" "$app/alcyo" || fail "the program does not carry $intent"
  grep -qa "$intent" "$executable" || fail "the extension does not carry $intent"
done
grep -qa ListeningAttributes "$app/alcyo" || fail "the program does not carry ListeningAttributes"

for lang in en zh-Hans zh-Hant ja ko es fr de pt ru it; do
  strings="$appex/$lang.lproj/Localizable.strings"
  [ -f "$strings" ] && plutil -lint -s "$strings" || fail "no good $lang.lproj/Localizable.strings in the extension"
  strings="$app/$lang.lproj/InfoPlist.strings"
  [ -f "$strings" ] && plutil -lint -s "$strings" && grep -q quick-action-listen "$strings" || fail "no good $lang.lproj/InfoPlist.strings in the app"
done

if [ "${SIGNED:-0}" = 1 ]; then
  for bundle in "$appex" "$app"; do
    echo "--- $(basename "$bundle"): signature"
    codesign -dvvv "$bundle" 2>&1 | grep -vE '^(Hash|CandidateCDHash|CDHash)' || fail "$(basename "$bundle") is not signed"
    echo "--- $(basename "$bundle"): entitlements"
    codesign -d --entitlements - --xml "$bundle" > "$work/ent.plist" 2>/dev/null || fail "no entitlements on $(basename "$bundle")"
    plutil -p "$work/ent.plist"
    id=$(/usr/libexec/PlistBuddy -c 'Print :application-identifier' "$work/ent.plist" 2>/dev/null || true)
    case "$id" in
      *."$(get "$bundle" CFBundleIdentifier)") ;;
      *) fail "$(basename "$bundle") is signed as $id, not for $(get "$bundle" CFBundleIdentifier)" ;;
    esac
    /usr/libexec/PlistBuddy -c 'Print :com.apple.security.application-groups' "$work/ent.plist" 2>/dev/null | grep -q 'group.app.alcyo.board' ||
      echo "::warning::$(basename "$bundle") is signed without the App Group group.app.alcyo.board"
    [ -f "$bundle/embedded.mobileprovision" ] || fail "no embedded.mobileprovision in $(basename "$bundle")"
  done
  [ "$(codesign -dvvv "$appex" 2>&1 | sed -n 's/^TeamIdentifier=//p')" = "$(codesign -dvvv "$app" 2>&1 | sed -n 's/^TeamIdentifier=//p')" ] || fail "the app and the extension are signed by different teams"
  codesign --verify --strict --deep --verbose=2 "$app" || fail "the app's signature does not verify"
fi

[ "$failed" = 0 ] || exit 1
echo "the app and its widget extension are as they should be"
