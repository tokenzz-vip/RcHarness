#!/usr/bin/env bash
# Runs every automated check that needs no remote, permissions or audio hardware.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"

# Release fixtures use their own temporary directories. Overlap DMG creation
# with the native checks, but keep the XCTest window tests serial.
echo "==> starting build and release script tests in parallel"
release_log="$(mktemp "${TMPDIR:-/tmp}/rcharness-release-tests.XXXXXX")"
python3 -B -m unittest discover -s "${ROOT}/scripts/tests" -p 'test_*.py' >"${release_log}" 2>&1 &
release_pid=$!

finish_release_tests() {
  local result=0
  wait "${release_pid}" || result=$?
  echo "==> build and release script test results"
  cat "${release_log}"
  rm -f "${release_log}"
  return "${result}"
}
# Collect both logs without replacing a failing native check's exit status.
trap 'finish_release_tests || true' EXIT

echo "==> swift test"
swift test --package-path "${ROOT}"

echo "==> HAL driver tests (ASan/UBSan)"
"${ROOT}/scripts/test_microphone_driver.sh"

echo "==> audio exception guard + output probe"
# The probe exits 2 (skip) without microphone permission and an installed loopback.
status=0
"${ROOT}/scripts/test_audio_output.sh" || status=$?
if [[ ${status} -ne 0 && ${status} -ne 2 ]]; then exit "${status}"; fi

trap - EXIT
finish_release_tests
echo "All checks passed."
