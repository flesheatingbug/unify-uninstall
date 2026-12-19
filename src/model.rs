use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Pacman,
    Aur,
    Flatpak,
    Snap,
    AppImage,
    Pipx,
    Pip,
    Npm,
    Cargo,
    Apt,
    Dnf,
}

impl Source {
    pub const ALL: [Source; 11] = [
        Source::Pacman,
        Source::Aur,
        Source::Flatpak,
        Source::Snap,
        Source::AppImage,
        Source::Pipx,
        Source::Pip,
        Source::Npm,
        Source::Cargo,
        Source::Apt,
        Source::Dnf,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Source::Pacman => "Pacman",
            Source::Aur => "AUR",
            Source::Flatpak => "Flatpak",
            Source::Snap => "Snap",
            Source::AppImage => "AppImage",
            Source::Pipx => "pipx",
            Source::Pip => "pip (user)",
            Source::Npm => "npm (global)",
            Source::Cargo => "Cargo",
            Source::Apt => "APT",
            Source::Dnf => "DNF",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Package {
    pub source: Source,
    /// Identifier passed to the package manager.
    pub id: String,
    /// Human friendly name (from the .desktop file when there is one).
    pub name: String,
    pub version: String,
    pub description: String,
    /// Bytes on disk, when the source can tell.
    pub size: Option<u64>,
    pub icon: Option<String>,
    /// Has a launcher (.desktop entry), so the user sees it as an "app".
    pub is_app: bool,
    /// Installed on purpose rather than pulled in as a dependency.
    pub explicit: bool,
    /// Backend specific extra data: flatpak installation, AppImage path, ...
    pub extra: String,
    /// Paths of launchers that belong to this package (used to clean up AppImages).
    pub launchers: Vec<PathBuf>,
    pub removed: bool,
}

impl Package {
    pub fn new(source: Source, id: impl Into<String>) -> Self {
        let id = id.into();
        Package {
            source,
            name: id.clone(),
            id,
            version: String::new(),
            description: String::new(),
            size: None,
            icon: None,
            is_app: false,
            explicit: false,
            extra: String::new(),
            launchers: Vec::new(),
            removed: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Update {
    pub name: String,
    pub current: String,
    pub new: String,
}
