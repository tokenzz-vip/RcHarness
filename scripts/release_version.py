"""Validate a release tag and optionally stamp the staged app's Info.plist."""
import plistlib
import re
import sys
from pathlib import Path


def parse_tag(tag):
    number = r"(?:0|[1-9][0-9]*)"
    match = re.fullmatch(rf"v({number}\.{number}\.{number})(?:-((?:alpha|beta|rc)\.[1-9][0-9]*))?", tag)
    if not match:
        raise ValueError("Expected vMAJOR.MINOR.PATCH optionally followed by -alpha.N, -beta.N or -rc.N (N starts at 1).")
    return match.groups()


def stamp(info_path, version, prerelease):
    info = plistlib.loads(info_path.read_bytes())
    info["CFBundleShortVersionString"] = version
    if prerelease:
        info["RcHarnessPrerelease"] = prerelease
    else:
        info.pop("RcHarnessPrerelease", None)
    info_path.write_bytes(plistlib.dumps(info, sort_keys=False))


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3):
        sys.exit("usage: release_version.py <tag> [Info.plist]")
    try:
        parts = parse_tag(sys.argv[1])
    except ValueError as error:
        sys.exit(str(error))
    if len(sys.argv) == 3:
        stamp(Path(sys.argv[2]), *parts)
