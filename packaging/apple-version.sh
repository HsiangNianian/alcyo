# Apple's two versions for Info.plist files; sourced by packaging/{macos,ios}/package.sh. Linux, file names,
# the program and GitHub keep the whole SemVer (1.0.0-rc.1, 0.23.0-1); Apple's take only numbers.

# CFBundleShortVersionString: the version's three numbers, without its pre-release or build part.
apple_short() {
  core=${1%%[-+]*}
  case $core in
    [0-9]*.[0-9]*.[0-9]*) ;;
    *) echo "not a version: $1" >&2; return 1 ;;
  esac
  case $core in
    *[!0-9.]* | *.*.*.* | *..*) echo "not a version: $1" >&2; return 1 ;;
  esac
  printf '%s\n' "$core"
}

# CFBundleVersion, up to three numbers (Apple reads no more, so a fourth would make builds the same): BUILD_NUMBER if given, else the time in UTC to the second, so each build is after the last
# (and after 0.36.4 and earlier Macs, whose build was their version).
apple_build() {
  build=${BUILD_NUMBER:-$(date -u +%Y%m%d.%H%M%S)}
  case $build in
    '' | *[!0-9.]* | .* | *. | *..* | *.*.*.*) echo "not a build number (one to three numbers and dots): $build" >&2; return 1 ;;
  esac
  printf '%s\n' "$build"
}
