//! Which release file updates a copy of Pdfrp (2.0.0): the Windows installer, the macOS disk image
//! for its processor or, on Linux, the AppImage or the Debian package. Every release carries all
//! of them, and its SHA256SUMS.txt lists each one (`.github/workflows/release.yml`). The check
//! offers a newer release only when it has the file of this copy's kind ([`crate::check`]).
//!
//! The names, for version 2.0.0:
//!
//! | Package | File |
//! |---|---|
//! | [`Package::WindowsInstaller`] | `Pdfrp Kurulum 2.0.0.exe` (GitHub stores it as `Pdfrp.Kurulum.2.0.0.exe`) |
//! | [`Package::MacDiskImage`] | `Pdfrp-2.0.0-macos-aarch64.dmg`, `Pdfrp-2.0.0-macos-x86_64.dmg` |
//! | [`Package::AppImage`] | `Pdfrp-2.0.0-x86_64.AppImage` |
//! | [`Package::Deb`] | `pdfrp_2.0.0_amd64.deb` |

use crate::version::Version;

/// The processor a package is built for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Arch {
    X86_64,
    Aarch64,
}

impl Arch {
    /// The processor this program was built for; `None` for one no package is built for.
    pub fn this() -> Option<Arch> {
        if cfg!(target_arch = "x86_64") {
            Some(Arch::X86_64)
        } else if cfg!(target_arch = "aarch64") {
            Some(Arch::Aarch64)
        } else {
            None
        }
    }

    /// As the release's file names write it: `x86_64`, `aarch64`.
    pub fn name(self) -> &'static str {
        match self {
            Arch::X86_64 => "x86_64",
            Arch::Aarch64 => "aarch64",
        }
    }

    /// As Debian writes it: `amd64`, `arm64`.
    pub fn deb_name(self) -> &'static str {
        match self {
            Arch::X86_64 => "amd64",
            Arch::Aarch64 => "arm64",
        }
    }

    fn from_name(name: &str) -> Option<Arch> {
        [Arch::X86_64, Arch::Aarch64].into_iter().find(|a| a.name() == name)
    }

    fn from_deb_name(name: &str) -> Option<Arch> {
        [Arch::X86_64, Arch::Aarch64].into_iter().find(|a| a.deb_name() == name)
    }
}

/// One kind of release file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Package {
    /// Windows: the installer (Inno Setup, `kurulum/pdfrp.iss`). Its wizard installs the update.
    WindowsInstaller,
    /// macOS: the disk image for one processor. Finder opens it; the user drags Pdfrp into
    /// Applications.
    MacDiskImage(Arch),
    /// Linux, any distribution: the AppImage, which replaces the one this copy runs from.
    AppImage(Arch),
    /// Debian, Ubuntu and the like: the package, which the system's software installer opens.
    Deb(Arch),
}

impl Package {
    /// The file of `version` (see the table in the module's documentation).
    pub fn file_name(self, version: &Version) -> String {
        match self {
            Package::WindowsInstaller => format!("Pdfrp Kurulum {version}.exe"),
            Package::MacDiskImage(arch) => format!("Pdfrp-{version}-macos-{}.dmg", arch.name()),
            Package::AppImage(arch) => format!("Pdfrp-{version}-{}.AppImage", arch.name()),
            Package::Deb(arch) => format!("pdfrp_{version}_{}.deb", arch.deb_name()),
        }
    }

    /// The package that updates the running copy: the installer on Windows, the disk image for
    /// this processor on macOS; on Linux the AppImage when the copy runs from one (the AppImage
    /// runtime sets `APPIMAGE`), else the Debian package. `None` on a system or processor no
    /// package is built for.
    pub fn this_copy() -> Option<Package> {
        let appimage = std::env::var_os("APPIMAGE").is_some_and(|v| !v.is_empty());
        Package::for_system(std::env::consts::OS, Arch::this()?, appimage)
    }

    /// [`Package::this_copy`] for a system as `std::env::consts::OS` names it, a processor, and
    /// whether the copy runs from an AppImage.
    pub fn for_system(os: &str, arch: Arch, appimage: bool) -> Option<Package> {
        match os {
            "windows" => Some(Package::WindowsInstaller),
            "macos" => Some(Package::MacDiskImage(arch)),
            "linux" if appimage => Some(Package::AppImage(arch)),
            "linux" => Some(Package::Deb(arch)),
            _ => None,
        }
    }

    /// The package and version a file name names, when it is exactly one of
    /// [`Package::file_name`]'s (letter case included, the version written as it writes it):
    /// what the clean-up of old downloads keeps to.
    pub fn parse(name: &str) -> Option<(Package, Version)> {
        if let Some(version) = name.strip_prefix("Pdfrp Kurulum ").and_then(|rest| rest.strip_suffix(".exe")) {
            return Some((Package::WindowsInstaller, exact(version)?));
        }
        if let Some(rest) = name.strip_prefix("Pdfrp-") {
            if let Some(rest) = rest.strip_suffix(".dmg") {
                let (version, arch) = rest.rsplit_once("-macos-")?;
                return Some((Package::MacDiskImage(Arch::from_name(arch)?), exact(version)?));
            }
            let (version, arch) = rest.strip_suffix(".AppImage")?.rsplit_once('-')?;
            return Some((Package::AppImage(Arch::from_name(arch)?), exact(version)?));
        }
        let (version, arch) = name.strip_prefix("pdfrp_")?.strip_suffix(".deb")?.rsplit_once('_')?;
        Some((Package::Deb(Arch::from_deb_name(arch)?), exact(version)?))
    }
}

/// `text` as a version, only when it is written the way [`Version`]'s `Display` writes it: no
/// leading `v`, no build metadata, no spaces.
fn exact(text: &str) -> Option<Version> {
    Version::parse(text).filter(|v| v.to_string() == text)
}
