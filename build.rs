use std::path::PathBuf;

fn main() {
    #[cfg(target_os = "linux")]
    make_linker_symlinks();
}

/// GPUI links against `xkbcommon`, `xkbcommon-x11` and `xcb` with `#[link]`.
/// Some Linux systems only install the versioned runtime libraries (for
/// example `libxkbcommon.so.0`) without the unversioned `.so` symlinks that
/// normally come from the `-dev` packages. Point the linker at a directory of
/// local symlinks so a plain `cargo build` still works there.
#[cfg(target_os = "linux")]
fn make_linker_symlinks() {
    use std::fs;
    use std::os::unix::fs::symlink;

    let Ok(out_dir) = std::env::var("OUT_DIR") else {
        return;
    };
    let link_dir = PathBuf::from(out_dir).join("native-libs");
    if fs::create_dir_all(&link_dir).is_err() {
        return;
    }

    let search_dirs = [
        "/lib/x86_64-linux-gnu",
        "/usr/lib/x86_64-linux-gnu",
        "/lib64",
        "/usr/lib64",
        "/lib",
        "/usr/lib",
    ];

    for stem in ["libxkbcommon", "libxkbcommon-x11", "libxcb"] {
        let Some(versioned) = find_versioned_library(&search_dirs, stem) else {
            continue;
        };

        let link = link_dir.join(format!("{stem}.so"));
        if !link.exists() {
            let _ = symlink(versioned, link);
        }
    }

    println!("cargo:rustc-link-search=native={}", link_dir.display());
}

#[cfg(target_os = "linux")]
fn find_versioned_library(dirs: &[&str], stem: &str) -> Option<PathBuf> {
    use std::fs;

    let prefix = format!("{stem}.so.");
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with(&prefix) {
                return Some(entry.path());
            }
        }
    }

    None
}
