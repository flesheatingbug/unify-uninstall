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

## Install on Arch / CachyOS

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
```

Each package source is one file in `src/backends/` implementing the `Backend`
trait (`list`, `remove`, `updates`, optional `preview_remove`). To add a new
source, write a file there and add it to `backends::all()`.

## License

MIT
