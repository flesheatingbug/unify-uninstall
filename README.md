# Unify Uninstall

A "Programs and Features" for Linux. One window that lists every app on your
machine no matter where it came from, shows how much space it takes, and
uninstalls it with the right tool. Built with Rust, GTK4 and libadwaita.

![Installed apps](docs/installed.png)

## What it does

- **Installed**: one searchable list across all sources, with version and size.
  Filter by source, show only apps (things with a launcher), things you
  installed on purpose, or everything including libraries. Sort by name or size.
- **Uninstall**: runs the source's own remove command. System packages go
  through polkit (`pkexec`), so you only type your password when needed. For
  pacman it shows which unneeded dependencies go too (`pacman -Rns`).
- **Leftovers**: after an uninstall it offers to trash the app's folders in
  `~/.config`, `~/.local/share`, `~/.cache` and `~/.var/app`. The Leftovers tab
  scans your whole home for folders no installed app seems to own.
  Everything goes to the Trash, so it can be restored.
- **Updates**: lists pending updates per source with an "Update all" button.
  pacman/AUR upgrades open in a terminal so you can answer prompts.
- **Sort by date**: newest or oldest installed, recently or least recently used.
  "Used" is a best guess from when the app last wrote its settings or cache
  (most distros mount disks `noatime`, so access times alone aren't reliable).
- **System package warning**: kernels, drivers, the desktop, boot and package
  manager pieces, and anything other packages depend on get a red warning and
  need an extra tick before they can be removed.

## Supported sources

| Source | List | Size | Uninstall | Updates |
|---|---|---|---|---|
| pacman | yes | yes | `pacman -Rns` (polkit) | `checkupdates` (pacman-contrib) |
| AUR (foreign packages) | yes | yes | `pacman -Rns` (polkit) | `paru` or `yay` |
| Flatpak (user and system) | apps and runtimes | yes | `flatpak uninstall` | yes |
| Snap | yes | yes | `snap remove` (polkit) | yes |
| AppImage | scans ~/Applications, ~/AppImages, ~/.local/bin, ~/bin, ~/Downloads, /opt | yes | deletes the file and its launchers | no |
| pipx | yes | yes | `pipx uninstall` | upgrade all only |
| pip `--user` | yes | no | `pip uninstall` | yes |
| npm global | yes | yes | `npm uninstall -g` | yes |
| cargo install | yes | yes | `cargo uninstall` | with `cargo-update` |
| APT (Debian/Ubuntu) | yes | yes | `apt-get remove` (polkit) | yes |
| DNF (Fedora) | yes | yes | `dnf remove` (polkit) | yes |

Sources whose tool isn't installed are skipped automatically.

## Install the AppImage

Download `unify-uninstall-<version>-x86_64.AppImage` from the
[Releases page](https://github.com/flesheatingbug/unify-uninstall/releases),
make it executable and run it:

```sh
chmod +x unify-uninstall-*-x86_64.AppImage
./unify-uninstall-*-x86_64.AppImage
```

Keep it somewhere in your home folder (for example `~/Applications`). When a
new release is out the app shows a banner; **Update** downloads it and replaces
the file, then **Restart** opens the new version. The AppImage also carries
update information for AppImageUpdate and Gear Lever.

The update check uses GitHub's public API, so it only works while the
repository is public.

## Install on Arch / CachyOS (PKGBUILD)

```sh
sudo pacman -S --needed base-devel rust gtk4 libadwaita pacman-contrib
git clone https://github.com/flesheatingbug/unify-uninstall
cd unify-uninstall
makepkg -si
```

Then open **Unify Uninstall** from your app menu.

## Develop

```sh
cargo run                 # the app
cargo run -- --list       # every package as TSV, no GUI
cargo run -- --leftovers  # orphaned folders, no GUI
cargo test
./build-aux/appimage.sh   # AppImage into ./dist (Ubuntu 24.04 + libgtk-4-dev, libadwaita-1-dev)
```

## Releasing

1. Bump `version` in `Cargo.toml` (and `pkgver` in `PKGBUILD`), commit.
2. `git tag v<version> && git push origin v<version>`
3. The Release workflow tests, builds the AppImage and publishes it with its
   `.zsync` file.

Each package source is one file in `src/backends/` implementing the `Backend`
trait (`list`, `remove`, `updates`, optional `preview_remove`). To add a new
source, write a file there and add it to `backends::all()`.

## License

MIT
