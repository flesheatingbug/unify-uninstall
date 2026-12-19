# Unify Uninstall

A "Programs and Features" for Linux. One window that lists every app on your
machine no matter where it came from, shows how much space it takes, and
uninstalls it with the right tool. Built with Rust, GTK4 and libadwaita.

![Installed apps](docs/installed.png)

## What it does

- **Installed**: one table of everything, whatever it came from, with Name,
  Size, Type (pacman, AUR, Flatpak...), install date and last use. Click a
  column header to sort. Filter by type, show only apps (things with a
  launcher), things you installed on purpose, everything including libraries,
  or only what has an update.
- **Update**: each row gets an Update button when a newer version exists.
  Updates are checked on launch and when you press Refresh. On Arch, updating a
  repo package runs a full `pacman -Syu`, because partial upgrades aren't
  supported.
- **Used by**: the Show button lists what needs a package, for example which
  apps use Java, split into apps, direct and indirect dependents (indirect ones
  need `pactree` from pacman-contrib) and optional users.
- **Uninstall**: runs the source's own remove command. For pacman it shows
  which unneeded dependencies go too (`pacman -Rns`).
- **One password per session**: the first action that needs administrator
  rights asks once through polkit; later ones reuse that until you close the
  app. Only package manager programs can be run that way.
- **Leftovers**: after an uninstall it offers to trash the app's folders in
  `~/.config`, `~/.local/share`, `~/.cache` and `~/.var/app`. The Leftovers tab
  scans your whole home for folders no installed app seems to own.
  Everything goes to the Trash, so it can be restored.
- **Updates**: lists pending updates per source with an "Update all" button.
  pacman/AUR upgrades open in a terminal so you can answer prompts.
- **Last used** is a best guess from when the app last wrote its settings or cache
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
| AppImage | usual folders (~/Applications, ~/AppImages, ~/Downloads, ~/Desktop, /opt...) checked by content, anything a launcher points at, and any *.AppImage elsewhere in your home folder | yes | deletes the file and its launchers | no |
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

On first start it adds itself to your app menu and taskbar with its icon
(a launcher in `~/.local/share/applications`). Keep it somewhere in your home folder (for example `~/Applications`). When a
new release is out the app downloads it by itself and replaces the file; press
**Restart** in the banner to switch to it. The AppImage also carries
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

Bump `version` in `Cargo.toml` (and `pkgver` in `PKGBUILD`) and push to `main`.
The Release workflow tests, builds the AppImage and, because no release exists
for that version yet, publishes `v<version>` with the AppImage and its `.zsync`
file. Pushes that don't change the version are built and tested only. Running
copies of the AppImage pick the new release up on their next start.

## License

MIT
