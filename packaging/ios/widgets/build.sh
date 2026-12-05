#!/bin/sh
# Build the widget extension, AlcyoWidgets.appex, and the app's App Intents metadata, unsigned, at the app's version:
#   packaging/ios/widgets/build.sh <version> <build>
# leaving target/widgets/AlcyoWidgets.appex (its strings tables included) and target/widgets/Metadata.appintents,
# which package.sh copies into Alcyo.app. Needs a Mac with Xcode; XcodeGen, which makes the Xcode project of
# project.yml, is downloaded once into target/ at the version pinned here.
set -eu

version="$1"
build="$2"
root=$(cd "$(dirname "$0")/../../.." && pwd)
here="$root/packaging/ios/widgets"
out="$root/target/widgets"

xcodegen_version=2.48.0
xcodegen_sha256=620c9f0dc10849f94728ab5df52d225ebab8187439dd6fee1925e59e80dff892
xcodegen="$root/target/tools/xcodegen-$xcodegen_version/xcodegen/bin/xcodegen"
if [ ! -x "$xcodegen" ]; then
  rm -rf "$root/target/tools/xcodegen-$xcodegen_version"
  mkdir -p "$root/target/tools/xcodegen-$xcodegen_version"
  zip="$root/target/tools/xcodegen-$xcodegen_version.zip"
  curl -fsSL -o "$zip" "https://github.com/yonaskolb/XcodeGen/releases/download/$xcodegen_version/xcodegen.zip"
  echo "$xcodegen_sha256  $zip" | shasum -a 256 -c - > /dev/null || { echo "xcodegen.zip is not the one pinned" >&2; rm -f "$zip"; exit 1; }
  unzip -q "$zip" -d "$root/target/tools/xcodegen-$xcodegen_version"
  rm -f "$zip"
fi

rm -rf "$out"
mkdir -p "$out"
# The project is made beside the spec, whose paths are relative to it, and left out of the checkout (.gitignore).
"$xcodegen" generate --quiet --spec "$here/project.yml" --project "$here"
xcodebuild -project "$here/AlcyoWidgets.xcodeproj" -target AlcyoIntentsHost -configuration Release -sdk iphoneos -arch arm64 \
  SYMROOT="$out/build" OBJROOT="$out/obj" MARKETING_VERSION="$version" CURRENT_PROJECT_VERSION="$build" \
  CODE_SIGNING_ALLOWED=NO -quiet build

host="$out/build/Release-iphoneos/AlcyoIntentsHost.app"
[ -d "$host/PlugIns/AlcyoWidgets.appex" ] || { echo "xcodebuild made no AlcyoWidgets.appex" >&2; exit 1; }
[ -d "$host/Metadata.appintents" ] || { echo "xcodebuild extracted no App Intents metadata for the app" >&2; exit 1; }
[ -d "$host/PlugIns/AlcyoWidgets.appex/Metadata.appintents" ] || { echo "xcodebuild extracted no App Intents metadata for the extension" >&2; exit 1; }
cp -R "$host/PlugIns/AlcyoWidgets.appex" "$out/"
cp -R "$host/Metadata.appintents" "$out/"
python3 -I "$here/strings.py" "$root" "$out/AlcyoWidgets.appex"
for strings in "$out"/AlcyoWidgets.appex/*.lproj/Localizable.strings; do
  plutil -lint -s "$strings"
done
echo "built AlcyoWidgets.appex $version ($build) and the app's App Intents metadata:"
ls "$out/AlcyoWidgets.appex" "$out/Metadata.appintents"
