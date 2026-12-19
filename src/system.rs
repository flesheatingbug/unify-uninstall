//! Knowledge about packages that keep the computer running.

pub const CRITICAL_REASON: &str =
    "It's a core part of the system (kernel, boot, drivers, desktop or package manager). \
     Removing it can leave you without a desktop or unable to boot.";

const CRITICAL: &[&str] = &[
    "base", "filesystem", "glibc", "gcc-libs", "systemd", "systemd-libs", "systemd-sysvcompat",
    "pacman", "pacman-mirrorlist", "archlinux-keyring", "cachyos-keyring", "cachyos-mirrorlist",
    "sudo", "doas", "bash", "zsh", "fish", "coreutils", "util-linux", "shadow", "pam", "iproute2",
    "grub", "refind", "limine", "efibootmgr", "systemd-boot-manager", "mkinitcpio", "dracut",
    "booster", "linux-firmware", "amd-ucode", "intel-ucode", "dbus", "dbus-broker", "polkit",
    "networkmanager", "iwd", "wpa_supplicant", "pipewire", "wireplumber", "pipewire-pulse", "mesa",
    "xorg-server", "xorg-xwayland", "wayland", "sddm", "gdm", "lightdm", "plasma-desktop",
    "plasma-workspace", "kwin", "gnome-shell", "mutter", "gnome-session", "cryptsetup", "lvm2",
    "btrfs-progs", "e2fsprogs", "xfsprogs", "dosfstools", "ca-certificates", "openssl", "zlib",
    "apt", "dpkg", "dnf", "rpm", "libc6", "libc-bin", "init", "systemd-sysv", "ubuntu-desktop",
    "fedora-release", "kernel", "kernel-core", "flatpak", "snapd", "unify-uninstall",
];

const CRITICAL_PREFIX: &[&str] = &[
    "linux", "nvidia", "cachyos-", "xf86-video-", "vulkan-", "plasma-workspace", "kernel-",
    "grub-", "shim",
];

pub fn is_critical(id: &str) -> bool {
    // linux-headers, linux-api-headers and linux-tools aren't needed to boot.
    let harmless = ["linux-headers", "linux-api-headers", "linux-tools", "linux-docs"];
    if harmless.iter().any(|h| id.starts_with(h)) || id.ends_with("-headers") {
        return false;
    }
    CRITICAL.contains(&id) || CRITICAL_PREFIX.iter().any(|p| id.starts_with(p))
}

pub fn needed_by(names: &[String]) -> String {
    let shown: Vec<&str> = names.iter().take(8).map(String::as_str).collect();
    let more = names.len().saturating_sub(shown.len());
    let mut s = format!(
        "{} other installed package{} need{} it: {}",
        names.len(),
        if names.len() == 1 { "" } else { "s" },
        if names.len() == 1 { "s" } else { "" },
        shown.join(", ")
    );
    if more > 0 {
        s.push_str(&format!(" and {more} more"));
    }
    s.push('.');
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critical() {
        assert!(is_critical("linux-cachyos"));
        assert!(is_critical("nvidia-open-dkms"));
        assert!(is_critical("systemd"));
        assert!(!is_critical("linux-cachyos-headers"));
        assert!(!is_critical("firefox"));
        assert_eq!(needed_by(&["a".into()]), "1 other installed package needs it: a.");
    }
}
