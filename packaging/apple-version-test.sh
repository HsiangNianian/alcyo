#!/bin/sh
# packaging/apple-version.sh, checked without Xcode or signing: sh packaging/apple-version-test.sh
set -u
. "$(dirname "$0")/apple-version.sh"
fail=0
for pair in 1.0.0-rc.1=1.0.0 0.21.1-5=0.21.1 0.23.0-1=0.23.0 1.2.3-beta.2+ci.7=1.2.3 0.36.4=0.36.4; do
  got=$(apple_short "${pair%%=*}") && [ "$got" = "${pair#*=}" ] || { echo "short ${pair%%=*}: '$got'" >&2; fail=1; }
done
for bad in 1.0 1.x.0 1.0.0.0 ''; do
  apple_short "$bad" >/dev/null 2>&1 && { echo "short took '$bad'" >&2; fail=1; }
done
[ "$(BUILD_NUMBER=20261218.1530 apple_build)" = 20261218.1530 ] || { echo "BUILD_NUMBER not used" >&2; fail=1; }
[ "$(BUILD_NUMBER=1.2.3 apple_build)" = 1.2.3 ] || { echo "three numbers refused" >&2; fail=1; }
for bad in 1.0.0-rc.1 1.2.3.4; do
  BUILD_NUMBER=$bad apple_build >/dev/null 2>&1 && { echo "build took '$bad'" >&2; fail=1; }
done
(unset BUILD_NUMBER; apple_build) | grep -qx '[0-9]\{8\}\.[0-9]\{6\}' || { echo "default build is not the UTC time" >&2; fail=1; }
[ "$fail" -eq 0 ] && echo "apple versions ok"
exit "$fail"
