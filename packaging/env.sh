# shellcheck shell=bash
# Shared setup for the packaging scripts. Source it: `. "$(dirname "$0")/../env.sh"`.
#
# Exports:
#   ROOT                    workspace root
#   VERSION                 [workspace.package] version from Cargo.toml (override: MIGEZ_VERSION)
#   MIGEZ_BUILD_LABEL    optional label for a local or patched build (letters, digits, dots);
#                           compiled into `--version` and About, and appended to the package release
#   DIST                    output directory for release artifacts (default: $ROOT/dist/release)
#   MIGEZ_BUILD_SHA    git commit, recorded in the macOS Info.plist (MigezBuildCommit)
#   MIGEZ_BUILD_DATE   UTC build date, YYYY-MM-DD
#   CARGO_TARGET_DIR        cargo's target dir (default: $ROOT/target)

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export ROOT

# The version lives in exactly one place: `[workspace.package] version` in the root Cargo.toml.
# (`cargo xtask version` prints the same thing; awk avoids compiling xtask here.)
workspace_version() {
  awk '
    /^\[/ { in_pkg = ($0 == "[workspace.package]") ; next }
    in_pkg && $1 == "version" { gsub(/[" ]/, "", $3); print $3; exit }
  ' "$ROOT/Cargo.toml"
  return
}

VERSION="${MIGEZ_VERSION:-$(workspace_version)}"
if [[ -z "$VERSION" ]]; then
  echo "error: could not read [workspace.package] version from $ROOT/Cargo.toml" >&2
  exit 1
fi
export VERSION

# A labelled build says so in `--version` and About (migez_engine::build_info) and in its
# package release (packaging/linux/nfpm.yaml), so it can't be mistaken for the release.
if [[ -n "${MIGEZ_BUILD_LABEL:-}" ]]; then
  case "$MIGEZ_BUILD_LABEL" in
    *[!A-Za-z0-9.]* | .* | *.)
      echo "error: MIGEZ_BUILD_LABEL may hold only letters, digits and inner dots: $MIGEZ_BUILD_LABEL" >&2
      exit 1
      ;;
    *) ;;
  esac
  export MIGEZ_BUILD_LABEL
fi

DIST="${DIST:-$ROOT/dist/release}"
mkdir -p "$DIST"
export DIST

if [[ -z "${MIGEZ_BUILD_SHA:-}" ]]; then
  MIGEZ_BUILD_SHA="$(git -C "$ROOT" rev-parse HEAD 2>/dev/null || true)"
fi
export MIGEZ_BUILD_SHA
export MIGEZ_BUILD_DATE="${MIGEZ_BUILD_DATE:-$(date -u +%Y-%m-%d)}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"

# Emit a GitHub Actions warning (plain stderr outside Actions).
warn() {
  if [[ -n "${GITHUB_ACTIONS:-}" ]]; then echo "::warning::$*"; else echo "warning: $*" >&2; fi
  return
}

# Copy licence and readme files that exist into a package directory. Pdfrp 1.3.0: the same set
# the Windows installer puts in its `lisanslar` folder (kurulum/pdfrp.iss): the attribution list,
# the fonts', icons' and logo's licences, fxtranslate's MPL-2.0 (the translation helper and the
# language modules) with the C++ headers' licences, and the third-party Rust components' licences
# when kurulum/lisans-listesi.ps1 has written them.
copy_docs() {
  local dest="$1" f
  for f in README.md LICENSE LICENSE-MIT licenses/LICENSE-APACHE-upstream.txt COPYRIGHT NOTICE ATTRIBUTION.md; do
    if [[ -f "$ROOT/$f" ]]; then cp "$ROOT/$f" "$dest/"; fi
  done
  for f in "$ROOT"/assets/fonts/OFL-*.txt "$ROOT"/assets/icons/LICENSE-lucide.txt "$ROOT"/licenses/*.txt; do
    if [[ -f "$f" ]]; then cp "$f" "$dest/"; fi
  done
  # The Pdfrp name and logo are not under the MIT licence (assets/pdfrp/LICENSE.txt).
  if [[ -f "$ROOT/assets/pdfrp/LICENSE.txt" ]]; then cp "$ROOT/assets/pdfrp/LICENSE.txt" "$dest/LICENSE-pdfrp-logo.txt"; fi
  if [[ -f "$ROOT/vendor/fxtranslate/LICENSE" ]]; then
    cp "$ROOT/vendor/fxtranslate/LICENSE" "$dest/LICENSE-MPL-2.0.txt"
    mkdir -p "$dest/fxtranslate"
    for f in gemmology xsimd; do
      if [[ -f "$ROOT/vendor/fxtranslate/vendor/$f/LICENSE" ]]; then cp "$ROOT/vendor/fxtranslate/vendor/$f/LICENSE" "$dest/fxtranslate/$f-LICENSE.txt"; fi
    done
  fi
  if [[ -d "$ROOT/vendor/edit-session" ]]; then
    mkdir -p "$dest/edit-session"
    for f in "$ROOT"/vendor/edit-session/LICENSE-*; do
      if [[ -f "$f" ]]; then cp "$f" "$dest/edit-session/"; fi
    done
  fi
  if [[ -f "$ROOT/i18n/LICENSE-MIT" ]]; then
    mkdir -p "$dest/craft-i18n"
    cp "$ROOT/i18n/LICENSE-MIT" "$dest/craft-i18n/"
  fi
  if [[ -f "$ROOT/kurulum/cikti/ucuncu-taraf-lisanslar.html" ]]; then cp "$ROOT/kurulum/cikti/ucuncu-taraf-lisanslar.html" "$dest/"; fi
  copy_font_licences "$dest"
  return
}

# The hicolor icon theme of the freedesktop packages (Linux, FreeBSD), named after the app id
# ($2): the Pdfrp icon's PNG renderings (assets/pdfrp/simge-<size>.png, drawn from simge.svg) and
# the vector itself. Plain mkdir and cp: FreeBSD's install(1) has no -D.
stage_hicolor() {
  local dest="$1" id="$2" size
  for size in 16 24 32 48 64 128 256 512; do
    mkdir -p "$dest/${size}x${size}/apps"
    cp "$ROOT/assets/pdfrp/simge-$size.png" "$dest/${size}x${size}/apps/$id.png"
  done
  mkdir -p "$dest/scalable/apps"
  cp "$ROOT/assets/pdfrp/simge.svg" "$dest/scalable/apps/$id.svg"
  return
}

# The offline translation helper (pdfrp-ceviri), built twice like on Windows: MIGEZ_CEVIRI_DIR
# names a folder holding <build>/pdfrp-ceviri for the fast build $2 (avx2 on x86_64, i8mm on
# aarch64; empty for none) and for portable. They are copied to $1/<build>/pdfrp-ceviri, where
# the app looks (crates/translate/src/helper.rs). $3 strips them (optional; `true` to keep the
# symbols, as the macOS signing needs untouched files). Without MIGEZ_CEVIRI_DIR: a warning,
# and the package has no translation helper (Translate then says it isn't installed).
stage_ceviri() {
  local dest="$1" fast="$2" strip_tool="${3:-strip}" build exe
  if [[ -z "${MIGEZ_CEVIRI_DIR:-}" ]]; then
    warn "MIGEZ_CEVIRI_DIR is not set: the package has no offline translation helper"
    return 0
  fi
  # shellcheck disable=SC2086 # an empty $fast is no build
  for build in $fast portable; do
    exe="$MIGEZ_CEVIRI_DIR/$build/pdfrp-ceviri"
    if [[ ! -f "$exe" ]]; then
      echo "error: $exe not found (MIGEZ_CEVIRI_DIR=$MIGEZ_CEVIRI_DIR)" >&2
      exit 1
    fi
    mkdir -p "$dest/$build"
    cp "$exe" "$dest/$build/pdfrp-ceviri"
    chmod 755 "$dest/$build/pdfrp-ceviri"
    "$strip_tool" "$dest/$build/pdfrp-ceviri" 2>/dev/null || true
  done
  echo "translation helper in $dest:"
  ls -lR "$dest"
  return
}

# Builds made with the optional craft-fonts input (MIGEZ_FONTS_DIR, set for every release) embed
# its fonts, so the package carries their licences: fonts/<family>/OFL.txt -> OFL-<family>.txt.
copy_font_licences() {
  local dest="$1" f family
  [[ -n "${MIGEZ_FONTS_DIR:-}" ]] || return 0
  for f in "$MIGEZ_FONTS_DIR"/fonts/*/OFL.txt; do
    [[ -f "$f" ]] || continue
    family="$(basename "$(dirname "$f")")"
    cp "$f" "$dest/OFL-$family.txt"
  done
}

# Fetch the OCR models into a package directory (#103): `cargo xtask models DEST` downloads every
# ATTRIBUTION.toml `kind = "model"` file, verified by SHA-256, with its licence text and an
# ATTRIBUTION.txt crediting them. DEST must be where migez_ocr::Models::dirs_beside_exe looks
# from the installed executable. Nothing here names a model file, so a model added to the manifest
# later ships without changing the packaging.
stage_models() {
  local dest="$1"
  mkdir -p "$dest"
  dest="$(cd "$dest" && pwd)"
  (cd "$ROOT" && cargo xtask models "$dest")
  rm -f "$dest"/*.part
  if ! ls "$dest"/*.LICENCE.txt >/dev/null 2>&1 || [[ ! -s "$dest/ATTRIBUTION.txt" ]]; then
    echo "error: no OCR models in $dest after cargo xtask models" >&2
    exit 1
  fi
  echo "OCR models in $dest:"
  ls -l "$dest"
}

# Portable SHA-256 of a file (prints just the hash).
sha256() {
  local file="$1"
  if command -v sha256sum >/dev/null; then sha256sum "$file" | cut -d' ' -f1; else shasum -a 256 "$file" | cut -d' ' -f1; fi
  return
}
