#!/usr/bin/env bash
# Build unify-uninstall-<version>-x86_64.AppImage (+ .zsync) into ./dist.
# Used by .github/workflows/release.yml; also works locally on Ubuntu 24.04
# with libgtk-4-dev, libadwaita-1-dev, librsvg2-dev and file installed.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${VERSION:-$(grep -m1 '^version' "$ROOT/Cargo.toml" | cut -d'"' -f2)}"
ARCH=x86_64
REPO_OWNER="${REPO_OWNER:-flesheatingbug}"
REPO_NAME="${REPO_NAME:-unify-uninstall}"
WORK="$ROOT/build-appimage"
TOOLS="$WORK/tools"
OUT="$ROOT/dist"

rm -rf "$WORK/AppDir"
mkdir -p "$TOOLS" "$OUT"

cd "$ROOT"
cargo build --release --locked

fetch() { [ -x "$TOOLS/$1" ] || { curl -fsSLo "$TOOLS/$1" "$2"; chmod +x "$TOOLS/$1"; }; }
fetch linuxdeploy https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-x86_64.AppImage
fetch linuxdeploy-plugin-gtk.sh https://raw.githubusercontent.com/linuxdeploy/linuxdeploy-plugin-gtk/master/linuxdeploy-plugin-gtk.sh
fetch appimagetool https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage

export PATH="$TOOLS:$PATH"
export APPIMAGE_EXTRACT_AND_RUN=1   # no FUSE needed in CI
export DEPLOY_GTK_VERSION=4
export NO_STRIP=1                   # linuxdeploy's strip is too old for newer libs

cd "$WORK"
linuxdeploy \
  --appdir AppDir \
  --executable "$ROOT/target/release/unify-uninstall" \
  --desktop-file "$ROOT/data/io.github.UnifyUninstall.desktop" \
  --icon-file "$ROOT/data/io.github.UnifyUninstall.svg" \
  --plugin gtk

# libadwaita styles itself and follows the system dark mode; forcing GTK_THEME
# breaks that, and GTK4 runs fine on Wayland.
HOOK=AppDir/apprun-hooks/linuxdeploy-plugin-gtk.sh
sed -i -e '/^export GTK_THEME=/d' \
       -e 's/^export GDK_BACKEND=x11.*/export GDK_BACKEND="${GDK_BACKEND:-wayland,x11}"/' "$HOOK"
grep -q "^export GTK_THEME=" "$HOOK" && { echo "failed to patch $HOOK" >&2; exit 1; } || true

# Lets AppImageUpdate, Gear Lever and the app's own updater find new releases.
UPDATE_INFO="gh-releases-zsync|$REPO_OWNER|$REPO_NAME|latest|unify-uninstall-*-$ARCH.AppImage.zsync"
NAME="unify-uninstall-$VERSION-$ARCH.AppImage"
# Build next to the AppDir, then move into place (works even if an old copy is running).
ARCH=$ARCH appimagetool --updateinformation "$UPDATE_INFO" AppDir "$NAME"
mv -f "$NAME" "$OUT/"
mv -f "$NAME.zsync" "$OUT/"
ls -la "$OUT"
