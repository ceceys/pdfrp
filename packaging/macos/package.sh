#!/usr/bin/env bash
# Build, sign and (optionally) notarize the macOS release artifacts:
#
#   $DIST/Pdfrp-<version>-macos-<arch>.dmg         Pdfrp.app on a drag-to-Applications DMG
#   $DIST/migez-cli-<version>-macos-<arch>.zip     the headless CLI
#
# <arch> is aarch64, x86_64 or universal. Pdfrp 1.3.0: the release workflow builds one DMG per
# processor (aarch64 and x86_64), named as the app's update check looks for them
# (crates/update/src/package.rs); it doesn't publish the CLI zip.
#
# Usage: packaging/macos/package.sh [--arch universal|aarch64|x86_64] [--skip-build]
#
# The offline translation helper (pdfrp-ceviri): MIGEZ_CEVIRI_DIR names a folder holding
# <build>/pdfrp-ceviri, built for this --arch: i8mm (aarch64) or avx2 (x86_64), and portable. They
# go to Pdfrp.app/Contents/MacOS/ceviri/<build>/, where the app looks (crates/translate/src/helper.rs),
# and are signed with the app. A universal app gets no helper (a warning).
#
# Signing (env):
#   MACOS_SIGN_IDENTITY   codesign identity (name or SHA-1). Default "-" = ad-hoc: the app runs on
#                         Apple silicon (which requires a signature) but Gatekeeper asks before the
#                         first start (docs/mac-linux-kurulum.md). In CI, import-cert.sh sets it when
#                         the APPLE_CERTIFICATE secret exists.
#   MACOS_KEYCHAIN        keychain holding the identity (optional)
# Notarization (env; all three needed, and a real identity):
#   APPLE_ID, APPLE_PASSWORD (app-specific password), APPLE_TEAM_ID
set -euo pipefail
# shellcheck source=../env.sh
. "$(dirname "${BASH_SOURCE[0]}")/../env.sh"
HERE="$ROOT/packaging/macos"

ARCH=universal
SKIP_BUILD=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --arch) ARCH="$2"; shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    -h | --help) sed -n '2,26p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
case "$ARCH" in
  universal) TARGETS=(aarch64-apple-darwin x86_64-apple-darwin); FAST_BUILD= ;;
  aarch64) TARGETS=(aarch64-apple-darwin); FAST_BUILD=i8mm ;;
  x86_64) TARGETS=(x86_64-apple-darwin); FAST_BUILD=avx2 ;;
  *) echo "unknown --arch $ARCH" >&2; exit 2 ;;
esac

# Keep in sync with LSMinimumSystemVersion in Info.plist.in. The translation helper's C++ kernel
# needs 10.15 or later (std::aligned_alloc), which 11.0 covers on Intel Macs too.
export MACOSX_DEPLOYMENT_TARGET=11.0
IDENTITY="${MACOS_SIGN_IDENTITY:--}"
SHORT_VERSION="${VERSION%%-*}"
LABEL_SUFFIX="${MIGEZ_BUILD_LABEL:+-$MIGEZ_BUILD_LABEL}"
WORK="$CARGO_TARGET_DIR/macos-package"
APP="$WORK/Pdfrp.app"
DMG="$DIST/Pdfrp-$VERSION$LABEL_SUFFIX-macos-$ARCH.dmg"
CLI_ZIP="$DIST/migez-cli-$VERSION$LABEL_SUFFIX-macos-$ARCH.zip"
# Whether this Mac runs what was built (an Intel build on Apple silicon needs Rosetta 2).
HOST_ARCH="$(uname -m)"
[[ "$HOST_ARCH" = arm64 ]] && HOST_ARCH=aarch64
RUNS_HERE=0
if [[ "$ARCH" = universal || "$ARCH" = "$HOST_ARCH" ]]; then RUNS_HERE=1; fi

NOTARIZE=0
if [[ "$IDENTITY" = "-" ]]; then
  warn "macOS: ad-hoc signing (no MACOS_SIGN_IDENTITY); artifacts are not notarized"
elif [[ -n "${APPLE_ID:-}" ]] && [[ -n "${APPLE_PASSWORD:-}" ]] && [[ -n "${APPLE_TEAM_ID:-}" ]]; then
  NOTARIZE=1
else
  warn "macOS: APPLE_ID / APPLE_PASSWORD / APPLE_TEAM_ID incomplete; signed but not notarized"
fi

echo "==> Pdfrp $VERSION for macOS ($ARCH), identity: $IDENTITY, notarize: $NOTARIZE"

# ---- build -------------------------------------------------------------------------------------
if [[ "$SKIP_BUILD" = 0 ]]; then
  args=()
  for t in "${TARGETS[@]}"; do args+=(--target "$t"); done
  (cd "$ROOT" && cargo build --release --locked -p migez-pdf -p migez-cli "${args[@]}")
fi

rm -rf "$WORK"
mkdir -p "$WORK/bin"
for bin in migez-pdf migez-cli; do
  inputs=()
  for t in "${TARGETS[@]}"; do inputs+=("$CARGO_TARGET_DIR/$t/release/$bin"); done
  lipo -create -output "$WORK/bin/$bin" "${inputs[@]}"
  lipo -info "$WORK/bin/$bin"
done

# ---- signing helpers ---------------------------------------------------------------------------
sign() {
  # Hardened runtime + secure timestamp for a real identity; ad-hoc can't be timestamped.
  local ts=(--timestamp)
  [[ "$IDENTITY" = "-" ]] && ts=(--timestamp=none)
  local kc=()
  [[ -n "${MACOS_KEYCHAIN:-}" ]] && kc=(--keychain "$MACOS_KEYCHAIN")
  codesign --force --sign "$IDENTITY" ${kc[@]+"${kc[@]}"} "${ts[@]}" "$@"
}

# `stapler staple` and `stapler validate` both fetch the ticket from Apple's CloudKit, and a dropped
# connection there (NSURLErrorDomain -1005, "Error 68") fails them although notarization worked.
# Both are idempotent, so retry with a pause; a missing or bad ticket still fails every try.
stapler_retry() {
  local try
  for try in 1 2 3 4; do
    xcrun stapler "$1" "$2" && return 0
    [[ "$try" = 4 ]] && break
    echo "stapler $1 failed (try $try of 4); retrying in $((try * 20)) s" >&2
    sleep $((try * 20))
  done
  echo "error: stapler $1 $(basename "$2") failed 4 times" >&2
  exit 1
}

notarize() {
  local file="$1" out id status
  echo "==> notarizing $(basename "$file") (this can take a few minutes)"
  out="$(xcrun notarytool submit "$file" --apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" \
    --team-id "$APPLE_TEAM_ID" --wait --timeout 1h --output-format json)" || true
  echo "$out"
  id="$(printf '%s' "$out" | plutil -extract id raw -o - - 2>/dev/null || true)"
  status="$(printf '%s' "$out" | plutil -extract status raw -o - - 2>/dev/null || true)"
  if [[ "$status" != "Accepted" ]]; then
    if [[ -n "$id" ]]; then
      xcrun notarytool log "$id" --apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" --team-id "$APPLE_TEAM_ID" || true
    fi
    echo "error: notarization of $(basename "$file") failed (status: ${status:-unknown})" >&2
    exit 1
  fi
}

# The app icon (.icns) from the Pdfrp icon's PNG renderings (assets/pdfrp/simge-<size>.png): each
# point size and its @2x. iconutil comes with macOS.
make_icns() {
  local out="$1" set="$WORK/Pdfrp.iconset" size
  mkdir -p "$set"
  for size in 16 32 128 256 512; do
    cp "$ROOT/assets/pdfrp/simge-$size.png" "$set/icon_${size}x${size}.png"
    cp "$ROOT/assets/pdfrp/simge-$((size * 2)).png" "$set/icon_${size}x${size}@2x.png"
  done
  iconutil -c icns -o "$out" "$set"
}

# ---- Pdfrp.app ----------------------------------------------------------------------------
echo "==> assembling $APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
# Executable and icon carry the display name (CFBundleExecutable / CFBundleIconFile).
cp "$WORK/bin/migez-pdf" "$APP/Contents/MacOS/Pdfrp"
make_icns "$APP/Contents/Resources/Pdfrp.icns"
# Required embedded-font notices are independent of optional font inputs; the licences are the
# same set the Windows installer carries (packaging/env.sh `copy_docs`).
mkdir -p "$APP/Contents/Resources/Licenses"
copy_docs "$APP/Contents/Resources/Licenses"
cp "$ROOT/NOTICE" "$APP/Contents/Resources/NOTICE"
# The standard About panel (Pdfrp menu > About Pdfrp) shows Credits.rtf under the version.
cp "$HERE/Credits.rtf" "$APP/Contents/Resources/Credits.rtf"
# OCR models: the app finds them at Contents/MacOS/../Resources/models. Before signing, so the
# bundle's seal covers them.
stage_models "$APP/Contents/Resources/models"
# The offline translation helper, beside the program. Not stripped: signed below as it is.
if [[ "$ARCH" = universal ]]; then
  warn "macOS universal: no translation helper (build one app per processor for it)"
else
  stage_ceviri "$APP/Contents/MacOS/ceviri" "$FAST_BUILD" true
fi
sed -e "s/@VERSION@/$VERSION/g" -e "s/@SHORT_VERSION@/$SHORT_VERSION/g" \
  -e "s/@BUILD_SHA@/${MIGEZ_BUILD_SHA:-unknown}/g" \
  "$HERE/Info.plist.in" >"$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist"
printf 'APPL????' >"$APP/Contents/PkgInfo"

# Sign inside-out: nested code first (the translation helper's builds), then the main
# executable, then the bundle itself (no --deep on the final signature).
if [[ -d "$APP/Contents/MacOS/ceviri" ]]; then
  while IFS= read -r -d '' helper; do
    sign --options runtime "$helper"
  done < <(find "$APP/Contents/MacOS/ceviri" -type f -name pdfrp-ceviri -print0)
fi
sign --options runtime --entitlements "$HERE/entitlements.plist" "$APP/Contents/MacOS/Pdfrp"
sign --options runtime --entitlements "$HERE/entitlements.plist" "$APP"
codesign --verify --strict --deep --verbose=2 "$APP"

if [[ "$NOTARIZE" = 1 ]]; then
  ditto -c -k --keepParent "$APP" "$WORK/Pdfrp-notarize.zip"
  notarize "$WORK/Pdfrp-notarize.zip"
  stapler_retry staple "$APP"
  stapler_retry validate "$APP"
  spctl --assess --type execute -vvv "$APP"
fi

# ---- DMG ---------------------------------------------------------------------------------------
echo "==> building $DMG"
STAGE="$WORK/dmg"
mkdir -p "$STAGE"
ditto "$APP" "$STAGE/Pdfrp.app"
ln -s /Applications "$STAGE/Applications"
# Finder shows the image's default window (upstream's background and layout are gone).
rm -f "$DMG"
# `hdiutil create -srcfolder` writes the files as they are. `makehybrid -hfs` gave every file a
# com.apple.FinderInfo (a Finder location of -1,-1), which `codesign --verify --strict` rejects as
# "Finder information, or similar detritus" on the app in the image and on a copy installed from it,
# so MDM and compliance checks reported a correctly notarized app as damaged (#390). `create`
# attaches a device while it copies, which fails now and then on CI runners ("Resource busy"), so
# it gets a few tries.
# Usage: hdiutil_retry <what> <hdiutil args…>; tries five times with growing pauses.
hdiutil_retry() {
  local what="$1" attempt
  shift
  for attempt in 1 2 3 4 5; do
    if hdiutil "$@"; then
      return 0
    fi
    [[ "$attempt" = 5 ]] && { echo "hdiutil $what failed 5 times" >&2; return 1; }
    warn "hdiutil $what failed (attempt $attempt of 5); retrying in $((attempt * 10))s"
    sleep $((attempt * 10))
  done
}
hdiutil_retry create create -srcfolder "$STAGE" -volname "Pdfrp" -fs HFS+ -format UDZO -imagekey zlib-level=9 -ov "$DMG"
sign "$DMG"
codesign --verify --strict --verbose=2 "$DMG"
# The app inside the image must still pass --strict, so a makehybrid-style regression can't ship.
MOUNT="$WORK/dmg-check"
rm -rf "$MOUNT"
mkdir -p "$MOUNT"
hdiutil_retry attach attach -nobrowse -readonly -mountpoint "$MOUNT" "$DMG" >/dev/null
if ! codesign --verify --strict --deep --verbose=2 "$MOUNT/Pdfrp.app"; then
  hdiutil_retry detach detach "$MOUNT" >/dev/null || true
  exit 1
fi
hdiutil_retry detach detach "$MOUNT" >/dev/null
if [[ "$NOTARIZE" = 1 ]]; then
  notarize "$DMG"
  stapler_retry staple "$DMG"
  stapler_retry validate "$DMG"
  spctl --assess --type open --context context:primary-signature -vvv "$DMG"
fi

# ---- CLI ---------------------------------------------------------------------------------------
echo "==> building $CLI_ZIP"
CLI_DIR="$WORK/migez-cli-$VERSION$LABEL_SUFFIX-macos-$ARCH"
mkdir -p "$CLI_DIR"
cp "$WORK/bin/migez-cli" "$CLI_DIR/"
copy_docs "$CLI_DIR"
sign --options runtime "$CLI_DIR/migez-cli"
codesign --verify --strict --verbose=2 "$CLI_DIR/migez-cli"
rm -f "$CLI_ZIP"
ditto -c -k --keepParent "$CLI_DIR" "$CLI_ZIP"
# A bare Mach-O can't carry a stapled ticket; Gatekeeper looks the notarization up online.
if [[ "$NOTARIZE" = 1 ]]; then notarize "$CLI_ZIP"; fi

if [[ "$RUNS_HERE" = 1 ]]; then
  "$WORK/bin/migez-cli" --version
else
  echo "skipping --version: a $ARCH build doesn't run on this $HOST_ARCH Mac without Rosetta"
fi
echo "==> done"
ls -lh "$DMG" "$CLI_ZIP"
