#!/usr/bin/env bash
# Update README download links to a release tag.
# Usage: scripts/update-readme-release.sh <tag>
set -euo pipefail

tag="${1:?release tag required}"
case "$tag" in
  v*) ;;
  *) tag="v$tag" ;;
esac

python3 - "$tag" <<'PY'
import pathlib
import re
import sys

tag = sys.argv[1]
path = pathlib.Path("README.md")
text = path.read_text(encoding="utf-8")
text = re.sub(
    r"/releases/(?:latest/download|download/v[^/]+)/",
    f"/releases/download/{tag}/",
    text,
)
text = re.sub(
    r"lvdou-speech-v[^/\]\)\s]+?-(?=(?:x86_64|aarch64)-(?:linux|macos|windows))",
    f"lvdou-speech-{tag}-",
    text,
)
path.write_text(text, encoding="utf-8")
PY

echo "README download links updated for $tag"