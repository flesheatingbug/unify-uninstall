# Build and install from a local checkout:  makepkg -si
pkgname=unify-uninstall
pkgver=0.5.1
pkgrel=1
pkgdesc="See, uninstall and update apps from pacman, AUR, Flatpak, Snap, AppImage, pipx, pip, npm and cargo in one place"
arch=('x86_64' 'aarch64')
url="https://github.com/flesheatingbug/unify-uninstall"
license=('MIT')
depends=('gtk4' 'libadwaita' 'polkit')
makedepends=('cargo')
optdepends=(
  'pacman-contrib: accurate update checks with checkupdates'
  'paru: AUR update checks and upgrades'
  'yay: AUR update checks and upgrades'
  'flatpak: manage Flatpak apps'
  'snapd: manage Snap packages'
  'python-pipx: manage pipx apps'
  'npm: manage global npm packages'
  'cargo-update: check cargo-installed crates for updates'
)
options=('!lto')

build() {
  cd "$startdir"
  export CARGO_TARGET_DIR="$srcdir/target"
  cargo build --release --locked
}

check() {
  cd "$startdir"
  export CARGO_TARGET_DIR="$srcdir/target"
  cargo test --release --locked
}

package() {
  install -Dm755 "$srcdir/target/release/unify-uninstall" "$pkgdir/usr/bin/unify-uninstall"
  install -Dm644 "$startdir/data/io.github.UnifyUninstall.desktop" \
    "$pkgdir/usr/share/applications/io.github.UnifyUninstall.desktop"
  install -Dm644 "$startdir/data/io.github.UnifyUninstall.svg" \
    "$pkgdir/usr/share/icons/hicolor/scalable/apps/io.github.UnifyUninstall.svg"
  install -Dm644 "$startdir/LICENSE" "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
}
