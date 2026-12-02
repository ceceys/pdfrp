#!/usr/bin/env bash
# Build and package Pdfrp for Linux (<arch> is x86_64 or aarch64, or riscv64 when cross-compiling):
#
#   $DIST/Pdfrp-<version>-<arch>.AppImage         any distro with glibc >= the build host's
#   $DIST/Pdfrp-<version>-<arch>.AppImage.zsync   delta updates (needs zsyncmake)
#   $DIST/pdfrp_<version>_<debarch>.deb           Debian, Ubuntu, Mint, Pop!_OS, ... (amd64, arm64)
#   $DIST/pdfrp-<version>-linux-<arch>.rpm        Fedora, openSUSE, RHEL, ...
#   $DIST/pdfrp-<version>-linux-<arch>.tar.gz     plain FHS-style tree (bin/, lib/, share/)
#   $DIST/migez-cli-<version>-linux-<arch>.tar.gz the headless CLI alone (servers, CI, agents)
#
# Pdfrp 1.3.0: the release workflow (.github/workflows/release.yml) builds the AppImage and the
# .deb; the names above are the ones the app's update check looks for (crates/update/src/package.rs).
#
# The offline translation helper (pdfrp-ceviri) is built separately, twice (the SIMD kernel and
# portable), like on Windows: MIGEZ_CEVIRI_DIR names a folder holding <build>/pdfrp-ceviri for
# build avx2 (x86_64) or i8mm (aarch64), and portable. They go to lib/pdfrp/ceviri/<build>/, where
# the app looks (crates/translate/src/helper.rs). Without MIGEZ_CEVIRI_DIR the packages have no
# translation helper and Translate says so.
#
# A local or patched build: set MIGEZ_BUILD_LABEL (e.g. `titlebar`). `--version` and About then
# show `0.7.1 (titlebar)`, file names carry `-titlebar`, and the .rpm/.deb release becomes
# `1.titlebar`, which upgrades over the release of the same version (and the next release over it).
#
# Cross-compiling (riscv64, tar only): set CROSS_ARCH (riscv64), CROSS_TARGET (the Rust target),
# CROSS_COMPILE (binutils prefix, for strip) and optionally EMULATOR (e.g. qemu-riscv64) to
# smoke-test the CLI.
#
# Usage: packaging/linux/package.sh [--skip-build] [--formats "appimage deb rpm tar cli"]
#
# Needs: cargo, curl and the network (the OCR models: cargo xtask models); nfpm for deb/rpm
# (https://nfpm.goreleaser.com); appimagetool for the AppImage (downloaded into $CARGO_TARGET_DIR
# if missing, pinned by SHA-256). Build on an old distro (CI: Ubuntu 22.04, glibc 2.35) so the
# binaries run on newer ones. Optional: desktop-file-validate, appstreamcli, zsyncmake (the zsync
# package) for the AppImage's .zsync. The icons come from assets/pdfrp/simge-<size>.png and
# simge.svg; nothing renders them here.
set -euo pipefail
# shellcheck source=../env.sh
. "$(dirname "${BASH_SOURCE[0]}")/../env.sh"
HERE="$ROOT/packaging/linux"
APP_ID=io.github.ceceys.Pdfrp

SKIP_BUILD=0
FORMATS="appimage deb rpm tar cli"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --skip-build) SKIP_BUILD=1; shift ;;
    --formats) FORMATS="$2"; shift 2 ;;
    -h | --help) sed -n '2,37p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

ARCH="${CROSS_ARCH:-$(uname -m)}"
case "$ARCH" in
  riscv64) DEB_ARCH=riscv64; FAST_BUILD= ;;
  x86_64) DEB_ARCH=amd64; FAST_BUILD=avx2 ;;
  aarch64 | arm64) ARCH=aarch64; DEB_ARCH=arm64; FAST_BUILD=i8mm ;;
  *) echo "unsupported architecture $ARCH" >&2; exit 2 ;;
esac
export MIGEZ_MAINTAINER="${MIGEZ_MAINTAINER:-Pdfrp <ceceys@users.noreply.github.com>}"
LABEL_SUFFIX="${MIGEZ_BUILD_LABEL:+-$MIGEZ_BUILD_LABEL}"
BASENAME="pdfrp-$VERSION$LABEL_SUFFIX-linux-$ARCH"
APPIMAGE_NAME="Pdfrp-$VERSION$LABEL_SUFFIX-$ARCH.AppImage"
DEB_NAME="pdfrp_$VERSION${LABEL_SUFFIX}_$DEB_ARCH.deb"

echo "==> Pdfrp $VERSION$LABEL_SUFFIX for Linux $ARCH ($FORMATS)"

if [[ "$SKIP_BUILD" = 0 ]]; then
  if [[ -n "${CROSS_TARGET:-}" ]]; then
    (cd "$ROOT" && cargo build --release --locked -p migez-pdf -p migez-cli --target "$CROSS_TARGET")
  else
    (cd "$ROOT" && cargo build --release --locked -p migez-pdf -p migez-cli)
  fi
fi
BIN="$CARGO_TARGET_DIR/${CROSS_TARGET:+$CROSS_TARGET/}release"
WORK="$CARGO_TARGET_DIR/linux-package"
STAGE="$WORK/root"
rm -rf "$WORK"

# ---- stage an FHS tree (shared by every format) -------------------------------------------------
install -Dm755 "$BIN/migez-pdf" "$STAGE/usr/bin/migez-pdf"
install -Dm755 "$BIN/migez-cli" "$STAGE/usr/bin/migez-cli"
"${CROSS_COMPILE:-}strip" "$STAGE/usr/bin/migez-pdf" "$STAGE/usr/bin/migez-cli" 2>/dev/null || true
install -Dm644 "$HERE/$APP_ID.desktop" "$STAGE/usr/share/applications/$APP_ID.desktop"
install -Dm644 "$HERE/$APP_ID.mime.xml" "$STAGE/usr/share/mime/packages/$APP_ID.xml"
mkdir -p "$STAGE/usr/share/metainfo"
sed -e "s/@VERSION@/$VERSION/g" -e "s/@DATE@/$MIGEZ_BUILD_DATE/g" \
  "$HERE/$APP_ID.metainfo.xml.in" >"$STAGE/usr/share/metainfo/$APP_ID.metainfo.xml"
stage_hicolor "$STAGE/usr/share/icons/hicolor" "$APP_ID"
mkdir -p "$STAGE/usr/share/doc/pdfrp"
copy_docs "$STAGE/usr/share/doc/pdfrp"
# OCR models: the app finds them at <bin>/../share/migez-pdf/models, so in every format below.
stage_models "$STAGE/usr/share/migez-pdf/models"
# The offline translation helper: <bin>/../lib/pdfrp/ceviri/<build>/pdfrp-ceviri.
mkdir -p "$STAGE/usr/lib/pdfrp"
stage_ceviri "$STAGE/usr/lib/pdfrp/ceviri" "$FAST_BUILD" "${CROSS_COMPILE:-}strip"

if command -v desktop-file-validate >/dev/null; then
  desktop-file-validate "$STAGE/usr/share/applications/$APP_ID.desktop"
fi
if command -v appstreamcli >/dev/null; then
  appstreamcli validate --no-net --explain "$STAGE/usr/share/metainfo/$APP_ID.metainfo.xml"
fi
if command -v xmllint >/dev/null; then
  xmllint --noout "$STAGE/usr/share/mime/packages/$APP_ID.xml"
fi

has() {
  local format="$1"
  case " $FORMATS " in *" $format "*) return 0 ;; *) return 1 ;; esac
}

verify_sha256() {
  local expected="$1"
  local target="$2"
  printf '%s  %s\n' "$expected" "$target" | sha256sum -c -
}

# ---- .tar.gz ------------------------------------------------------------------------------------
if has tar; then
  mkdir -p "$WORK/tar"
  cp -R "$STAGE/usr" "$WORK/tar/$BASENAME"
  tar -C "$WORK/tar" -czf "$DIST/$BASENAME.tar.gz" "$BASENAME"
  echo "wrote $DIST/$BASENAME.tar.gz"
fi

# ---- CLI-only .tar.gz ---------------------------------------------------------------------------
# The stripped migez-cli (and its opt-in MCP server) with the licences, for machines that never
# open a window. Like the other formats it needs glibc >= the build host's.
if has cli; then
  CLI_NAME="migez-cli-$VERSION$LABEL_SUFFIX-linux-$ARCH"
  CLI_DIR="$WORK/cli/$CLI_NAME"
  mkdir -p "$CLI_DIR"
  cp "$STAGE/usr/bin/migez-cli" "$CLI_DIR/"
  copy_docs "$CLI_DIR"
  tar -C "$WORK/cli" -czf "$DIST/$CLI_NAME.tar.gz" "$CLI_NAME"
  echo "wrote $DIST/$CLI_NAME.tar.gz"
fi

# ---- .deb / .rpm --------------------------------------------------------------------------------
RELEASE="1${MIGEZ_BUILD_LABEL:+.$MIGEZ_BUILD_LABEL}"

# The .deb with dpkg-deb, when nfpm isn't installed (the release workflow: dpkg-deb comes with
# Debian and Ubuntu, so nothing is downloaded for it). The same contents, relations and scripts as
# nfpm.yaml; keep the two in step.
build_deb_with_dpkg() {
  local out="$1" root="$WORK/deb" size deb_version tilde='~'
  # semver 1.3.0-rc.1 is Debian's 1.3.0~rc.1, which sorts before 1.3.0; the package release follows.
  deb_version="${VERSION/-/$tilde}-$RELEASE"
  rm -rf "$root"
  mkdir -p "$root/DEBIAN"
  cp -R "$STAGE/usr" "$root/usr"
  ln -s migez-pdf "$root/usr/bin/pdfrp"
  size="$(du -sk "$root/usr" | cut -f1)"
  cat >"$root/DEBIAN/control" <<EOF
Package: pdfrp
Version: $deb_version
Architecture: $DEB_ARCH
Maintainer: $MIGEZ_MAINTAINER
Installed-Size: $size
Depends: libc6 (>= 2.35), libgcc-s1, libxkbcommon0, libvulkan1 | libegl1
Recommends: cups-client, libwayland-client0, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxrandr2, mesa-vulkan-drivers, xdg-desktop-portal, xdg-utils
Suggests: tesseract-ocr, tesseract-ocr-tur, libreoffice-writer, libreoffice-calc, libreoffice-impress, chromium | chromium-browser
Section: graphics
Priority: optional
Homepage: https://github.com/ceceys/pdfrp
Description: PDF viewer and editor with a Turkish interface
 Open-source PDF viewer and editor with a Turkish interface: read, comment,
 fill and sign forms, organize, combine, split, edit, redact, protect and
 export PDFs; open UYAP Document Editor (UDF) files; translate offline.
 Includes migez-cli, a headless command runner and opt-in MCP server.
EOF
  install -m 755 "$HERE/postinst.sh" "$root/DEBIAN/postinst"
  install -m 755 "$HERE/postinst.sh" "$root/DEBIAN/postrm"
  dpkg-deb --root-owner-group -Zxz --build "$root" "$out"
  dpkg-deb --info "$out"
}

if has deb || has rpm; then
  if command -v nfpm >/dev/null; then
    export VERSION RELEASE
    export NFPM_ARCH="$DEB_ARCH"
    # nfpm expands env vars in fields like `version` and `arch`, but not in `contents[].src`.
    sed "s|\${STAGE}|$STAGE|g" "$HERE/nfpm.yaml" >"$WORK/nfpm.yaml"
    if has deb; then (cd "$ROOT" && nfpm package -f "$WORK/nfpm.yaml" -p deb -t "$DIST/$DEB_NAME"); fi
    if has rpm; then (cd "$ROOT" && nfpm package -f "$WORK/nfpm.yaml" -p rpm -t "$DIST/$BASENAME.rpm"); echo "wrote $DIST/$BASENAME.rpm"; fi
  elif has rpm; then
    echo "error: nfpm not found (https://nfpm.goreleaser.com/docs/install/); the .rpm needs it" >&2
    exit 1
  elif command -v dpkg-deb >/dev/null; then
    build_deb_with_dpkg "$DIST/$DEB_NAME"
  else
    echo "error: neither nfpm nor dpkg-deb found for the .deb" >&2
    exit 1
  fi
  if has deb; then echo "wrote $DIST/$DEB_NAME"; fi
fi

# ---- AppImage -----------------------------------------------------------------------------------
if has appimage; then
  APPIMAGETOOL_VERSION=1.9.1
  case "$ARCH" in
    x86_64) APPIMAGETOOL_SHA256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 ;;
    aarch64) APPIMAGETOOL_SHA256=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158 ;;
    *) APPIMAGETOOL_SHA256= ;;
  esac
  # appimagetool otherwise fetches the unpinned type2-runtime `continuous` build and embeds it.
  APPIMAGE_RUNTIME_VERSION=20251108
  case "$ARCH" in
    x86_64) APPIMAGE_RUNTIME_SHA256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
    aarch64) APPIMAGE_RUNTIME_SHA256=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
    *) APPIMAGE_RUNTIME_SHA256= ;;
  esac
  if [[ -z "$APPIMAGE_RUNTIME_SHA256" ]]; then
    echo "no pinned AppImage runtime for $ARCH; build the AppImage on x86_64 or aarch64" >&2
    exit 2
  fi
  APPDIR="$WORK/Pdfrp.AppDir"
  cp -R "$STAGE" "$APPDIR"
  ln -s usr/bin/migez-pdf "$APPDIR/AppRun"
  cp "$HERE/$APP_ID.desktop" "$APPDIR/$APP_ID.desktop"
  cp "$ROOT/assets/pdfrp/simge-256.png" "$APPDIR/$APP_ID.png"
  ln -s "$APP_ID.png" "$APPDIR/.DirIcon"

  TOOL="${APPIMAGETOOL:-$(command -v appimagetool || true)}"
  if [[ -z "$TOOL" ]]; then
    if [[ -z "$APPIMAGETOOL_SHA256" ]]; then
      echo "no pinned appimagetool for $ARCH; set APPIMAGETOOL or put appimagetool on PATH" >&2
      exit 2
    fi
    TOOL="$CARGO_TARGET_DIR/appimagetool-$APPIMAGETOOL_VERSION-$ARCH.AppImage"
    if [[ ! -x "$TOOL" ]]; then
      download="$TOOL.download"
      curl --proto '=https' -fsSL -o "$download" \
        "https://github.com/AppImage/appimagetool/releases/download/$APPIMAGETOOL_VERSION/appimagetool-$ARCH.AppImage"
      verify_sha256 "$APPIMAGETOOL_SHA256" "$download"
      chmod 755 "$download"
      mv "$download" "$TOOL"
    fi
    verify_sha256 "$APPIMAGETOOL_SHA256" "$TOOL"
  fi
  RUNTIME="$CARGO_TARGET_DIR/appimage-runtime-$APPIMAGE_RUNTIME_VERSION-$ARCH"
  if [[ ! -f "$RUNTIME" ]]; then
    download="$RUNTIME.download"
    curl --proto '=https' -fsSL -o "$download" \
      "https://github.com/AppImage/type2-runtime/releases/download/$APPIMAGE_RUNTIME_VERSION/runtime-$ARCH"
    verify_sha256 "$APPIMAGE_RUNTIME_SHA256" "$download"
    mv "$download" "$RUNTIME"
  fi
  verify_sha256 "$APPIMAGE_RUNTIME_SHA256" "$RUNTIME"
  # Absolute, because appimagetool runs in $DIST below (CARGO_TARGET_DIR or APPIMAGETOOL may be
  # relative, e.g. target/agent-<name>).
  OUT="$(cd "$DIST" && pwd)/$APPIMAGE_NAME"
  APPDIR="$(cd "$APPDIR" && pwd)"
  TOOL="$(cd "$(dirname "$TOOL")" && pwd)/$(basename "$TOOL")"
  RUNTIME="$(cd "$(dirname "$RUNTIME")" && pwd)/$(basename "$RUNTIME")"
  # A .zsync left by an earlier run would hide a missing zsyncmake and describe another file.
  rm -f "$OUT.zsync"
  # Update information: AppImageUpdate, AppImageLauncher and the like read it from the file and
  # fetch only the blocks that changed in a newer release, through the .zsync published next to
  # each AppImage on GitHub Releases. `latest` is the release marked Latest: always an app release
  # (v1.2.3), never the language modules' (models-v3.0, kurulum/ceviri-modelleri.ps1). Builds point
  # at their own releases through GITHUB_REPOSITORY (required).
  REPO="${GITHUB_REPOSITORY:?set GITHUB_REPOSITORY to owner/repo for AppImage update information}"
  UPDATE_INFO="gh-releases-zsync|${REPO%%/*}|${REPO#*/}|latest|Pdfrp-*-$ARCH.AppImage.zsync"
  # Extract-and-run: works without FUSE (containers, CI). The output embeds the static runtime,
  # so users don't need libfuse2 either. With zsyncmake on the host (CI installs the zsync
  # package) appimagetool also writes the .zsync, into its working directory, hence the cd.
  (cd "$DIST" && ARCH="$ARCH" APPIMAGE_EXTRACT_AND_RUN=1 "$TOOL" --no-appstream --runtime-file "$RUNTIME" -u "$UPDATE_INFO" "$APPDIR" "$OUT")
  echo "wrote $OUT"
  if [[ -s "$OUT.zsync" ]]; then
    echo "wrote $OUT.zsync"
  else
    warn "zsyncmake not found, so $OUT.zsync was not written; AppImage delta updates need it"
  fi
fi

if [[ -z "${CROSS_TARGET:-}" ]]; then
  "$STAGE/usr/bin/migez-cli" --version
elif [[ -n "${EMULATOR:-}" ]]; then
  "$EMULATOR" "$STAGE/usr/bin/migez-cli" --version
fi
echo "==> done"
ls -lh "$DIST"
