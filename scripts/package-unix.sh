#!/usr/bin/env bash
# Package release binaries for a Unix target.
# Usage: scripts/package-unix.sh <target-triple> <package-name> <full|minimal>
set -euo pipefail

target="${1:?target triple required}"
name="${2:?package name required}"
variant="${3:-full}"

case "$variant" in
  full) dir_name="$name" ;;
  minimal) dir_name="$name-minimal" ;;
  *) echo "unknown variant: $variant (expected full or minimal)" >&2; exit 1 ;;
esac

bin_dir="target/$target/release"
if [ ! -d "$bin_dir" ]; then
  bin_dir="target/release"
fi

out_dir="dist/$dir_name"
rm -rf "$out_dir"
mkdir -p "$out_dir/models" "$out_dir/docs"

for bin in lvdou-speech lvdou-speech-core lvdou-speech-server; do
  if [ ! -f "$bin_dir/$bin" ]; then
    echo "missing binary: $bin_dir/$bin" >&2
    exit 1
  fi
  cp "$bin_dir/$bin" "$out_dir/"
  chmod +x "$out_dir/$bin"
done

cp README.md LICENSE "$out_dir/"
cp models/lvdou-89kb.lvd models/g2p.zg2u "$out_dir/models/"
cp docs/api.md "$out_dir/docs/"

tar -C dist -czf "dist/$dir_name.tar.gz" "$dir_name"
echo "packaged: dist/$dir_name.tar.gz"