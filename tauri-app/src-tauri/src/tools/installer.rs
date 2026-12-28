//! Match Tauri bundle names across package managers. A missing build must
//! never fall back to a different CPU or an unrelated platform's installer.

#[derive(Clone, Copy)]
pub(super) struct Platform {
    architectures: &'static [&'static str],
    extensions: &'static [&'static str],
}

impl Platform {
    pub(super) fn current() -> Option<Self> {
        let debian =
            cfg!(target_os = "linux") && std::path::Path::new("/etc/debian_version").exists();
        if cfg!(target_os = "linux") && !debian && !std::path::Path::new("/usr/bin/rpm").exists() {
            return None;
        }
        Self::new(std::env::consts::OS, std::env::consts::ARCH, debian)
    }

    fn new(os: &str, arch: &str, debian: bool) -> Option<Self> {
        let architectures: &[_] = match arch {
            "x86_64" => &["x64", "amd64", "x86_64"],
            "aarch64" => &["arm64", "aarch64"],
            _ => return None,
        };
        let extensions: &[_] = match os {
            "windows" => &[".msi", ".exe", ".zip"],
            "macos" => &[".dmg"],
            "linux" if debian => &[".deb"],
            "linux" => &[".rpm"],
            _ => return None,
        };
        Some(Self {
            architectures,
            extensions,
        })
    }

    pub(super) fn priority(self, name: &str) -> Option<usize> {
        let name = name.to_ascii_lowercase();
        if !(name.starts_with("shareonelist_") || name.starts_with("shareonelist-"))
            || name.contains(['/', '\\', ':'])
        {
            return None;
        }
        // Only the Windows upgrade archive follows this naming convention.
        if name.ends_with(".zip") && !name.starts_with("shareonelist-v") {
            return None;
        }
        let matches_arch = self.architectures.iter().any(|arch| {
            name.match_indices(arch).any(|(i, _)| {
                let end = i + arch.len();
                name[..i].ends_with(['_', '.', '-']) && name[end..].starts_with(['_', '.', '-'])
            })
        });
        if !matches_arch {
            return None;
        }
        self.extensions.iter().position(|ext| name.ends_with(ext))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_matrix_matches_only_the_right_bundle() {
        let cases = [
            ("windows", "x86_64", false, "ShareOneList_2.3.4_x64.msi"),
            (
                "windows",
                "aarch64",
                false,
                "ShareOneList_2.3.4_arm64-setup.exe",
            ),
            ("macos", "x86_64", false, "ShareOneList_2.3.4_x64.dmg"),
            ("macos", "aarch64", false, "ShareOneList_2.3.4_aarch64.dmg"),
            ("linux", "x86_64", true, "ShareOneList_2.3.4_amd64.deb"),
            ("linux", "aarch64", true, "ShareOneList_2.3.4_arm64.deb"),
            ("linux", "x86_64", false, "ShareOneList-2.3.4-1.x86_64.rpm"),
            (
                "linux",
                "aarch64",
                false,
                "ShareOneList-2.3.4-1.aarch64.rpm",
            ),
        ];
        for (os, arch, debian, expected) in cases {
            let target = Platform::new(os, arch, debian).unwrap();
            for (_, _, _, name) in cases {
                assert_eq!(
                    target.priority(name).is_some(),
                    name == expected,
                    "{name} for {expected}"
                );
            }
        }
        assert!(Platform::new("linux", "x86_64", true)
            .unwrap()
            .priority("ShareOneListFake_2.3.4_amd64.deb")
            .is_none());
        assert!(Platform::new("linux", "riscv64", true).is_none());
        assert!(Platform::new("other", "x86_64", false).is_none());
    }

    #[test]
    fn windows_prefers_installer_and_rejects_unrelated_assets() {
        let platform = Platform::new("windows", "x86_64", false).unwrap();
        assert_eq!(
            platform.priority("ShareOneList_2.3.4_x64_en-US.msi"),
            Some(0)
        );
        assert_eq!(
            platform.priority("ShareOneList_2.3.4_x64-setup.exe"),
            Some(1)
        );
        assert_eq!(platform.priority("ShareOneList-v2.3.4-x64.zip"), Some(2));
        for name in [
            "ShareOneList_x64.msi.sig",
            "ShareOneList_myx64.msi",
            "ShareOneList.msi",
            "ShareOneList/../x_x64.exe",
            "Other_x64.exe",
            "ShareOneList_macos_x64.zip",
        ] {
            assert_eq!(platform.priority(name), None);
        }
    }
}
