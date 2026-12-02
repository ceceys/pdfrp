#!/usr/bin/env bash
# Render the Pdfrp icon's PNG files from its master vector, assets/pdfrp/simge.svg, when the logo
# changes: assets/pdfrp/simge-<size>.png for 16 to 1024 px. The packages read those files (the
# Linux hicolor theme: packaging/env.sh `stage_hicolor`; the macOS .icns: packaging/macos/package.sh,
# which runs iconutil). The Windows icon (assets/pdfrp/pdfrp.ico) is made separately.
#
# Pdfrp 1.3.0: the files in the repository were rendered from this vector together with the logo
# (2026-11-26); this script is for a later change. Needs resvg (brew install resvg / cargo install
# resvg). Afterwards record each new SHA-256 in ATTRIBUTION.toml, then `cargo xtask assets --write`.
#
#   packaging/icons.sh
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIR="$ROOT/assets/pdfrp"
SVG="$DIR/simge.svg"

command -v resvg >/dev/null || { echo "error: resvg not found (brew install resvg)" >&2; exit 1; }

for s in 16 24 32 48 64 128 256 512 1024; do
  resvg -w "$s" -h "$s" "$SVG" "$DIR/simge-$s.png" </dev/null
done
echo "icons written to $DIR; update their SHA-256 in ATTRIBUTION.toml"
