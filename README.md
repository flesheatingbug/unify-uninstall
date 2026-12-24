# Unify Uninstall

A "Programs and Features" for Linux. One window lists every app on your
computer, wherever it came from: pacman, the AUR, Flatpak, Snap, AppImages,
pipx, pip, npm and cargo (plus APT and DNF on Debian/Ubuntu and Fedora). For
each one you can see how much space it takes and what needs it, then update
or uninstall it. When you uninstall something, the app also cleans up the
files it left behind.

Built with Rust, GTK4 and libadwaita. Made on and for CachyOS / Arch, and works
on other distros too.

![Installed tab, sorted by size](docs/screenshots/installed.png)

## Features

### Installed

One table of everything installed, with **Name**, **Size**, **Type** (pacman,
AUR, Flatpak...), **Installed** and **Last used** columns. Click a column header
to sort by it, for example by size to find what's taking up space, or by last
used to find apps you've forgotten about.

- **Search** by name, package id or description. Hover over a row to see the
  description.
- **Filter by type**: all sources, or just pacman, Flatpak, AppImage and so on.
- **Show**: *Apps* (things with a menu entry), *Installed by me* (also command
  line tools you installed on purpose), *Everything* (including libraries and
  dependencies), or *Updates available*.

![Apps view](docs/screenshots/apps.png)

### Updates

Updates are checked when the app starts and when you press **Refresh**
(top left). Any row with a newer version gets an **Update** button.

- On Arch you can't safely update one repo package by itself, so updating a
  pacman package runs a full `pacman -Syu`. The app asks you before it does.
- AUR packages are updated with `paru` or `yay` in a terminal window.
- The **Updates** tab lists everything pending, grouped by source, with an
  **Update all** button for each source.

![Updates tab](docs/screenshots/updates.png)

### Used by

The **Show** button in the *Used by* column explains what a package is for,
for example which apps need Java. It lists:

- the apps that need it,
- packages that need it directly,
- packages that need it through something else (needs `pactree` from
  `pacman-contrib`),
- packages that only work better with it (optional).

For Flatpak runtimes it lists the apps that use that runtime.

![Used by dialog](docs/screenshots/usedby.png)

### Safe uninstalling

- Every source is removed with its own tool. pacman uses `pacman -Rns`, so
  dependencies nothing else needs go too. The confirmation lists them.
- **System package warning**: kernels, drivers, the desktop, boot and package
  manager parts, and anything other packages depend on get a red warning. You
  have to tick *I understand* before you can remove them.
- **One password per session**: the first action that needs administrator
  rights asks for your password once (polkit). Later actions reuse it until
  you close the app. Only package manager programs can run with that access.

![System package warning](docs/screenshots/warning.png)

### Console

The terminal button at the top right shows or hides a console at the bottom
of the window. It shows every command the app runs, such as updates,
uninstalls and cleanup, with its output as it happens. It also lists what each
update check found. Copy and Clear buttons are in its title bar, and the app
remembers whether you left it open.

![Console showing a failed npm update](docs/screenshots/console.png)

### Leftovers

After an uninstall, the app offers to move that app's settings and cache in
`~/.config`, `~/.local/share`, `~/.cache` and `~/.var/app` to the Trash.

The **Leftovers** tab scans your whole home folder for folders that no
installed app seems to own:

- **Likely leftovers**: data from Flatpak apps that are gone. These are
  ticked by default.
- **Possible leftovers**: names that don't match anything installed. Check
  these before you remove them. The folder button opens the folder in your
  file manager.

Everything goes to the Trash, so you can restore it.

![Leftovers tab](docs/screenshots/leftovers.png)

## Supported sources

| Source | Listed | Size | Uninstall | Updates |
|---|---|---|---|---|
| pacman | yes | yes | `pacman -Rns` | `checkupdates` (pacman-contrib), full `-Syu` |
| AUR (foreign packages) | yes | yes | `pacman -Rns` | `paru` or `yay` |
| Flatpak (user and system) | apps and runtimes | yes | `flatpak uninstall` | per app or all |
| Snap | yes | yes | `snap remove` | per snap or all |
| AppImage | anywhere in your home folder, /opt, and whatever menu entries point at | yes | deletes the file and its menu entries | no |
| pipx | yes | yes | `pipx uninstall` | upgrade |
| pip `--user` | yes | no | `pip uninstall` | per package or all |
| npm global | yes | yes | `npm uninstall -g` | per package or all |
| cargo install | yes | yes | `cargo uninstall` | with `cargo-update` |
| APT (Debian/Ubuntu) | yes | yes | `apt-get remove` | per package or all |
| DNF (Fedora) | yes | yes | `dnf remove` | per package or all |

Sources whose tool isn't installed are skipped automatically.

"Last used" is a best guess based on when the app last wrote its settings or
cache. Most distros mount disks with `noatime`, so file access times alone
aren't reliable.

## Install

### AppImage (recommended)

Download `unify-uninstall-<version>-x86_64.AppImage` from the
[Releases page](https://github.com/flesheatingbug/unify-uninstall/releases),
make it executable and run it:

```sh
chmod +x unify-uninstall-*-x86_64.AppImage
./unify-uninstall-*-x86_64.AppImage
```

- On first start it adds itself to your app menu and taskbar with its icon
  (a launcher in `~/.local/share/applications`).
- **It updates itself.** When a new release is out it downloads it and replaces
  the file. Press **Restart** in the banner to switch to it.
- Keep it somewhere in your home folder (for example `~/Applications`) so it
  can replace itself.

### PKGBUILD (Arch / CachyOS)

```sh
sudo pacman -S --needed base-devel rust gtk4 libadwaita pacman-contrib
git clone https://github.com/flesheatingbug/unify-uninstall
cd unify-uninstall
makepkg -si
```

Optional extras: `pacman-contrib` (update checks and the *Used by* indirect
list), `paru` or `yay` (AUR updates), `cargo-update` (cargo updates).

## Develop

```sh
cargo run                 # the app
cargo run -- --list       # every package as TSV, no window
cargo run -- --leftovers  # orphaned folders, no window
cargo test
./build-aux/appimage.sh   # AppImage into ./dist (Ubuntu 24.04 + libgtk-4-dev, libadwaita-1-dev)
```

Each package source is one file in `src/backends/` that implements the
`Backend` trait: `list`, `remove`, `update_one`, `updates`, `used_by` and
`system_warning`. To add a source, write a file there and add it to
`backends::all()`.

| Path | What it does |
|---|---|
| `src/backends/` | One file per package source |
| `src/ui/installed.rs` | The table, Update, Uninstall and Used by |
| `src/ui/updates.rs` | Updates tab |
| `src/ui/leftovers.rs` | Leftovers tab |
| `src/leftovers.rs` | Finds orphaned folders |
| `src/root.rs` | The once-per-session administrator helper |
| `src/self_update.rs` | Checks GitHub Releases and replaces the AppImage |
| `src/integrate.rs` | Adds the AppImage's menu entry and icon |

## Releasing

Bump `version` in `Cargo.toml` (and `pkgver` in `PKGBUILD`) and push to `main`.
The Release workflow runs the tests and builds the AppImage. If that version
has no release yet, it publishes `v<version>` with the AppImage and its
`.zsync` file. Pushes that don't change the version are only built and
tested. Copies of the AppImage that are already installed pick up the new
release the next time they start.

## License

MIT
