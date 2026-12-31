#!/usr/bin/env bash
set -euo pipefail
DEST="${1:-$(cd "$(dirname "$0")/.." && pwd)/models}"
mkdir -p "$DEST"
fetch() {
  local name="$1" url="$2" sha="$3" target="$DEST/$1"
  if [ -f "$target" ] && [ "$(sha256sum "$target" | awk '{print toupper($1)}')" = "$sha" ]; then
    echo "already present: $target"; return
  fi
  echo "downloading $url"
  curl -fL "$url" -o "$target"
  local got
  got="$(sha256sum "$target" | awk '{print toupper($1)}')"
  if [ "$got" != "$sha" ]; then rm -f "$target"; echo "sha256 mismatch for $target: $got" >&2; exit 1; fi
  echo "verified: $target"
}
fetch "lvdou-89kb.lvd" "https://raw.githubusercontent.com/di404/lvdou-tts/main/models/lvdou-89kb.lvd" "B7D9B5D5DAD1D80B877DC22A794DA64B4A0D1B809B554A6D5DFD866049E1A018"
fetch "g2p.zg2u" "https://raw.githubusercontent.com/di404/lvdou-tts/main/web/models/g2p.zg2u" "59E8220039D0D700EECD64B282F7C0DD949EFDB1FF514EE8667D17DFCC5A1CBB"
echo "models are in $DEST; upstream weights currently have no explicit license, verify before redistribution or commercial use"
