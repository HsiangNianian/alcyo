# Signing and notarizing the Mac app, sourced by package.sh. Plain sh has no local variables, so the
# functions' own carry a prefix and never touch the caller's.
#
# With a Developer ID certificate in MACOS_CERT_P12 (base64) and MACOS_CERT_PASSWORD, every program and
# library in the app is signed with it under the hardened runtime, and the app goes out in a disk image
# as well as a zip: drag Alcyo to Applications and it opens, with no Control-click. With NOTARIZE=1 and an
# App Store Connect API key (APPLE_API_KEY_P8 base64, APPLE_API_KEY_ID, APPLE_API_ISSUER_ID), the disk
# image is sent to Apple's notary service and its ticket stapled to it; the app inside is covered by the
# same ticket, which Gatekeeper finds online once it is copied out. The zip of the same build is published
# only with that ticket stapled to its app too (staple_zip), so a Mac offline can open it as well. Without a certificate the app is
# signed ad hoc as before, which Apple silicon requires to run at all.

entitlements="$root/packaging/macos/entitlements.plist"
identity="-"

# Put the certificate in a keychain of its own for this run.
setup_signing() {
  [ -n "${MACOS_CERT_P12:-}" ] || { echo "no MACOS_CERT_P12: signing ad hoc" >&2; return 0; }
  work=$(mktemp -d)
  keychain="$work/alcyo-signing.keychain-db"
  password=$(openssl rand -hex 16)
  printf '%s' "$MACOS_CERT_P12" | base64 --decode > "$work/cert.p12"
  security create-keychain -p "$password" "$keychain"
  security set-keychain-settings -lut 21600 "$keychain"
  security unlock-keychain -p "$password" "$keychain"
  security import "$work/cert.p12" -k "$keychain" -P "$MACOS_CERT_PASSWORD" -T /usr/bin/codesign
  # Apple's Developer ID intermediate, so the chain is whole whatever the machine carries.
  curl -fsSL -o "$work/DeveloperIDG2CA.cer" https://www.apple.com/certificateauthority/DeveloperIDG2CA.cer
  security import "$work/DeveloperIDG2CA.cer" -k "$keychain" || true
  security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" > /dev/null
  security list-keychains -d user -s "$keychain" $(security list-keychains -d user | tr -d '"')
  rm -f "$work/cert.p12"
  identity=$(security find-identity -v -p codesigning "$keychain" | awk '/Developer ID Application/ { print $2; exit }')
  [ -n "$identity" ] || { echo "the certificate holds no Developer ID Application identity" >&2; exit 1; }
  echo "signing with $(security find-identity -v -p codesigning "$keychain" | awk -F'"' '/Developer ID Application/ { print $2; exit }')"
}

signed() { [ "$identity" != "-" ]; }

# Every Mach-O file inside first, deepest first, then the app: codesign --deep would sign them without the
# hardened runtime or a timestamp, which notarization refuses.
sign_app() {
  sign_target=$1
  if ! signed; then
    codesign --force --deep --sign - "$sign_target"
    return
  fi
  find "$sign_target/Contents" -type f | awk '{ print length, $0 }' | sort -rn | cut -d' ' -f2- | while read -r file; do
    [ "$file" = "$sign_target/Contents/MacOS/alcyo" ] && continue
    if file -b "$file" | grep -q 'Mach-O'; then
      codesign --force --timestamp --options runtime --entitlements "$entitlements" --sign "$identity" "$file"
    fi
  done
  codesign --force --timestamp --options runtime --entitlements "$entitlements" --sign "$identity" "$sign_target"
  codesign --verify --strict --deep --verbose=2 "$sign_target"
}

# A disk image to drag the app out of, beside a link to Applications; signed, and notarized if asked.
make_dmg() {
  dmg_app=$1 dmg=$2
  stage=$(mktemp -d)
  ditto "$dmg_app" "$stage/Alcyo.app"
  ln -s /Applications "$stage/Applications"
  hdiutil create -quiet -volname Alcyo -srcfolder "$stage" -ov -format UDZO "$dmg"
  rm -rf "$stage"
  codesign --force --timestamp --sign "$identity" "$dmg"
  [ "${NOTARIZE:-0}" = 1 ] && notary_submit "$dmg"
  return 0
}

# Notarizing: every disk image is sent to Apple as soon as it is made, and its submission noted in
# target/package/notary-pending.txt. notary_wait then waits for all of them together, either at the end of
# package.sh or later in a job of its own (notarize-wait.sh): Apple's queue has taken from minutes to
# several hours, and the noted submissions let a later wait pick up where an earlier one stopped, without
# building or sending anything again. Each step retries, as long waits meet the odd network outage.
notary_list="$root/target/package/notary-pending.txt"
notary_key=""

notary() {
  if [ -z "$notary_key" ]; then
    notary_key=$(mktemp -d)/AuthKey.p8
    printf '%s' "$APPLE_API_KEY_P8" | base64 --decode > "$notary_key"
  fi
  xcrun notarytool "$@" --key "$notary_key" --key-id "$APPLE_API_KEY_ID" --issuer "$APPLE_API_ISSUER_ID"
}

json_field() {
  sed -n "s/.*\"$1\" *: *\"\([^\"]*\)\".*/\1/p" | head -1
}

notary_submit() {
  submit_dmg=$1
  for attempt in 1 2 3 4 5; do
    submit_id=$(notary submit "$submit_dmg" --output-format json 2>/dev/null | json_field id || true)
    [ -n "$submit_id" ] && break
    echo "sending $submit_dmg to Apple failed (attempt $attempt), trying again" >&2
    sleep 30
  done
  [ -n "$submit_id" ] || { echo "could not send $submit_dmg to Apple" >&2; exit 1; }
  echo "sent $submit_dmg to Apple: $submit_id"
  # By file name, so the list still holds wherever the images are unpacked again.
  printf '%s %s\n' "$submit_id" "$(basename "$submit_dmg")" >> "$notary_list"
}

# The app's code directory hash, which stapling and zipping must leave as it was.
cdhash() {
  codesign -dvvv "$1" 2>&1 | sed -n 's/^CDHash=//p' | head -1
}

# The zip of a build whose disk image Apple accepted, written to $2 with its app's ticket stapled: the app
# unpacked, stapled (Apple has the ticket for it from the image's submission: nothing is sent again),
# checked, zipped again as package.sh zips it, and that zip unpacked and checked once more (signature,
# ticket, the same code), all in a folder of its own beside $2, so the zip is renamed into place, whole,
# only once it has passed. Fails, leaving nothing there, when any of it does.
staple_zip() {
  zip_in=$1 zip_out=$2
  # Checked here: called as a condition, set -e does not stop a failed step.
  zip_work=$(mktemp -d "$(dirname "$zip_out")/.staple.XXXXXX") && [ -d "$zip_work" ] || return 1
  zip_app="$zip_work/in/Alcyo.app"
  if ditto -x -k "$zip_in" "$zip_work/in" \
    && [ "$(ls -A "$zip_work/in")" = Alcyo.app ] \
    && zip_hash=$(cdhash "$zip_app") && [ -n "$zip_hash" ] \
    && xcrun stapler staple "$zip_app" \
    && xcrun stapler validate "$zip_app" \
    && codesign --verify --strict --deep "$zip_app" \
    && ditto -c -k --keepParent "$zip_app" "$zip_work/stapled.zip" \
    && ditto -x -k "$zip_work/stapled.zip" "$zip_work/again" \
    && [ "$(ls -A "$zip_work/again")" = Alcyo.app ] \
    && codesign --verify --strict --deep "$zip_work/again/Alcyo.app" \
    && xcrun stapler validate "$zip_work/again/Alcyo.app" \
    && [ "$(cdhash "$zip_work/again/Alcyo.app")" = "$zip_hash" ] \
    && mv "$zip_work/stapled.zip" "$zip_out"; then
    zip_ok=0
  else
    zip_ok=1
  fi
  rm -rf "$zip_work"
  return $zip_ok
}

# What Apple accepted, image $1 (its name), stapled into $done_dir: the image, then its build's zip, each
# either done already or there as sent. 0 when both are done; 1 when stapling or a check failed, which may
# pass if tried again; 2 when one is in neither place, so nothing can be done for it (no zip stands in for
# an image, nor an image for a zip).
staple_accepted() {
  acc_from=$(dirname "$notary_list") acc_dmg=$1
  acc_zip="${acc_dmg%.dmg}.zip"
  if [ ! -f "$done_dir/$acc_dmg" ]; then
    [ -f "$acc_from/$acc_dmg" ] || { echo "$acc_dmg: neither as sent nor stapled" >&2; return 2; }
    xcrun stapler staple "$acc_from/$acc_dmg" && xcrun stapler validate "$acc_from/$acc_dmg" && mv "$acc_from/$acc_dmg" "$done_dir/" || return 1
  fi
  if [ ! -f "$done_dir/$acc_zip" ]; then
    [ -f "$acc_from/$acc_zip" ] || { echo "$acc_zip: neither as sent nor stapled" >&2; return 2; }
    staple_zip "$acc_from/$acc_zip" "$done_dir/$acc_zip" && rm -f "$acc_from/$acc_zip" || return 1
  fi
  return 0
}

# Wait for every noted submission, at most NOTARY_HOURS (default 3), stapling each ticket as it comes to
# the image and to its build's zip, into target/package/notarized/ (staple_accepted). Stapling is tried
# three times, half a minute apart, as a ticket may not be had just after the acceptance; one that still
# fails, or an image or zip missing, fails the wait once the rest are done, keeping what was stapled, for a
# re-run. A rejection prints Apple's log and fails.
notary_wait() {
  [ -s "$notary_list" ] || return 0
  hours=${NOTARY_HOURS:-3}
  deadline=$(( $(date +%s) + hours * 3600 ))
  done_dir="$(dirname "$notary_list")/notarized"
  mkdir -p "$done_dir"
  rm -rf "$done_dir"/.staple.*
  wait_failed=""
  left=$(awk '{ print $1 "=" $2 }' "$notary_list")
  while [ -n "$left" ]; do
    [ "$(date +%s)" -lt "$deadline" ] || { echo "Apple did not finish notarizing within $hours hours:" $left >&2; rm -f "$notary_key"; exit 1; }
    still=""
    for entry in $left; do
      wait_id=${entry%%=*} wait_dmg="$(dirname "$notary_list")/${entry#*=}"
      # A failed check, from the network or Apple, is asked again next time round.
      wait_status=$(notary info "$wait_id" --output-format json 2>/dev/null | json_field status || true)
      case "$wait_status" in
        Accepted)
          echo "notarized $wait_dmg"
          wait_try=1
          while :; do
            if staple_accepted "${entry#*=}"; then wait_rc=0; else wait_rc=$?; fi
            [ "$wait_rc" = 1 ] && [ "$wait_try" -lt 3 ] || break
            echo "stapling ${entry#*=} failed (try $wait_try of 3); trying again" >&2
            wait_try=$((wait_try + 1))
            sleep 30
          done
          [ "$wait_rc" = 0 ] || wait_failed="$wait_failed ${entry#*=}"
          ;;
        Invalid|Rejected)
          notary log "$wait_id" || true
          rm -f "$notary_key"
          echo "notarization of $wait_dmg: $wait_status" >&2
          exit 1
          ;;
        *) still="$still $entry" ;;
      esac
    done
    left=$still
    [ -z "$left" ] || sleep 30
  done
  rm -f "$notary_key"
  [ -z "$wait_failed" ] || { echo "accepted but not stapled, so not published:$wait_failed" >&2; exit 1; }
  rm -f "$notary_list"
}
