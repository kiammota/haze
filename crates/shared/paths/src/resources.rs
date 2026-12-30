// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Locate installed resources from the executable, independent of the working directory.

use std::path::{Path, PathBuf};

/// The installed resource directory, if this executable belongs to a packaged installation.
///
/// Linux AppImages and archives use `<prefix>/share/haze` beside `<prefix>/bin`.
/// macOS bundles use `Contents/Resources`, and a standalone executable uses a
/// `share/haze` directory beside it. `current_exe` resolves the AppImage's AppRun symlink.
pub fn bundled_resources() -> Option<PathBuf> {
    resources_for(&std::env::current_exe().ok()?)
}

fn resources_for(executable: &Path) -> Option<PathBuf> {
    let directory = executable.parent()?;
    let resources = if directory.file_name().is_some_and(|name| name == "MacOS")
        && directory
            .parent()?
            .file_name()
            .is_some_and(|name| name == "Contents")
    {
        directory.parent()?.join("Resources")
    } else if directory.file_name().is_some_and(|name| name == "bin") {
        directory.parent()?.join("share").join("haze")
    } else {
        directory.join("share").join("haze")
    };
    resources.is_dir().then_some(resources)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "haze-resources-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn finds_resources_relative_to_each_package_layout() {
        let root = TempDir::new();
        for (executable, resources) in [
            ("AppDir/usr/bin/haze", "AppDir/usr/share/haze"),
            ("Haze/bin/haze", "Haze/share/haze"),
            (
                "Haze.app/Contents/MacOS/haze",
                "Haze.app/Contents/Resources",
            ),
            ("Haze/Haze.exe", "Haze/share/haze"),
        ] {
            let directory = root.0.join(resources);
            fs::create_dir_all(&directory).unwrap();
            let sample = directory.join("Samples").join("Kick profundo [001].wav");
            fs::create_dir_all(sample.parent().unwrap()).unwrap();
            fs::write(&sample, b"sample").unwrap();
            let found = resources_for(&root.0.join(executable)).unwrap();
            assert_eq!(found, directory);
            assert_eq!(
                fs::read(found.join("Samples/Kick profundo [001].wav")).unwrap(),
                b"sample"
            );
        }
    }

    #[test]
    fn missing_resources_do_not_fall_back_to_the_working_directory() {
        let root = TempDir::new();
        assert_eq!(resources_for(&root.0.join("bin/haze")), None);
        assert_eq!(resources_for(&root.0.join("Haze.exe")), None);
    }
}
