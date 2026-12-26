#!/usr/bin/env bash
# Run only after notarization/stapling and final DMG packaging. No private key
# is written to disk or passed as a command-line argument.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="${1:?release assets directory required}"
TAG="${2:?release tag required}"
REPO="${3:-tokenzz-vip/RcHarness}"
ARCH="${4:?target architecture required: arm64 or x86_64}"
case "$ARCH" in arm64|x86_64) ;; *) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;; esac
ARCHIVE="$DIST/RcHarness-$TAG-macos-$ARCH.dmg"
FEED_NAME="appcast-$ARCH.xml"
python3 "$ROOT/scripts/release_version.py" "$TAG"
if [[ ! -f "$ARCHIVE" ]]; then
  echo 'Final release DMG is missing.' >&2; exit 1
fi
TOOLS="$ROOT/.build/artifacts/sparkle/Sparkle"
if [[ ! -x "$TOOLS/bin/generate_appcast" ]]; then
  echo 'Sparkle tools missing; run swift package resolve first.' >&2; exit 1
fi
ARGS=(--maximum-deltas 0 --maximum-versions 1 \
  --download-url-prefix "https://github.com/$REPO/releases/download/$TAG/" \
  --link "https://github.com/$REPO/releases/tag/$TAG")
if [[ "$TAG" == *-* ]]; then ARGS+=(--channel prerelease); fi

run_sparkle_tool() {
  local tool="$TOOLS/bin/$1"
  shift
  if [[ -n "${SPARKLE_PRIVATE_KEY:-}" ]]; then
    printf '%s' "$SPARKLE_PRIVATE_KEY" | "$tool" --ed-key-file - "$@"
  else
    "$tool" --account vip.tokenzz.rcharness "$@"
  fi
}

STAGE="$(mktemp -d "${DIST}/.rcharness-appcast.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
FEED="$STAGE/$FEED_NAME"
cp "$ARCHIVE" "$STAGE/"
run_sparkle_tool generate_appcast "${ARGS[@]}" "$STAGE"
if [[ ! -f "$FEED" ]]; then
  echo 'No architecture-specific appcast was generated.' >&2; exit 1
fi
if [[ "$TAG" == *-* ]]; then
  # Sparkle reads the numeric bundle version. Restore the suffix for display
  # and sign the final XML without changing the signed DMG enclosure.
  sed -E "s#(<(title|sparkle:shortVersionString)>)[0-9.]+</#\1${TAG#v}</#g" "$FEED" > "$STAGE/display.xml"
  mv "$STAGE/display.xml" "$FEED"
  run_sparkle_tool sign_update "$FEED"
fi
run_sparkle_tool sign_update --verify "$FEED"
# Fail closed if the archive was not signed (e.g. wrong key), or metadata
# differs from the app that will actually be shipped.
python3 -B "$ROOT/scripts/validate_update_feed.py" "$FEED" "$ARCHIVE" "$TAG" "$REPO" "$ARCH"
mv "$FEED" "$DIST/$FEED_NAME"
