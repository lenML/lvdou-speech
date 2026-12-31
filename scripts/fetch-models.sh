#!/usr/bin/env bash
set -euo pipefail
DEST="${1:-$(cd "$(dirname "$0")/.." && pwd)/models}"
mkdir -p "$DEST"
fetch() {
  local name="$1" url="$2" target="$DEST/$1"
  if [ -f "$target" ]; then
    echo "already present: $target"; return
  fi
  echo "downloading $url"
  curl -fL "$url" -o "$target"
  echo "downloaded: $target"
}
fetch "lvdou-89kb.lvd" "https://raw.githubusercontent.com/di404/lvdou-tts/main/models/lvdou-89kb.lvd"
fetch "g2p.zg2u" "https://raw.githubusercontent.com/di404/lvdou-tts/main/web/models/g2p.zg2u"
echo "models are in $DEST"
