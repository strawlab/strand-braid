// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

#![doc = include_str!("../README.md")]

use std::path::{Path, PathBuf};

/// The directories in which to look for files installed beside the running
/// program.
///
/// See [dirs_of]. Empty if the path of the running program cannot be found.
pub fn dirs() -> Vec<PathBuf> {
    match std::env::current_exe() {
        Ok(exe) => dirs_of(&exe),
        Err(_) => Vec::new(),
    }
}

/// The directories in which to look for files installed beside the program at
/// `exe`.
///
/// The first is the directory of `exe` as given. If `exe` is a symbolic link
/// (or a chain of them) to a file in another directory, that directory
/// follows. The second directory is in canonical form, which on Windows is a
/// verbatim path (`\\?\C:\...`).
pub fn dirs_of(exe: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let as_given = exe.parent().filter(|dir| !dir.as_os_str().is_empty());
    if let Some(dir) = as_given {
        dirs.push(dir.to_path_buf());
    }
    // `canonicalize` fails if `exe` does not exist, in which case there is
    // nowhere else to look.
    if let Ok(resolved) = std::fs::canonicalize(exe)
        && let Some(resolved_dir) = resolved.parent()
    {
        // Compare with the canonical form of the directory as given, so that
        // a link further up the path (or the verbatim form on Windows) does
        // not pass for a different directory.
        let same = as_given
            .and_then(|dir| std::fs::canonicalize(dir).ok())
            .is_some_and(|dir| dir == resolved_dir);
        if !same {
            dirs.push(resolved_dir.to_path_buf());
        }
    }
    dirs
}

/// Find the file named `file_name` beside the running program.
///
/// Returns the first of [dirs] which has it, with `file_name` joined. A
/// symbolic link to a file counts as the file.
pub fn find(file_name: impl AsRef<Path>) -> Option<PathBuf> {
    find_in(&dirs(), file_name.as_ref())
}

fn find_in(dirs: &[PathBuf], file_name: &Path) -> Option<PathBuf> {
    dirs.iter()
        .map(|dir| dir.join(file_name))
        .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A temporary directory, by its canonical path (the system's temporary
    /// directory may itself be reached through a symbolic link).
    fn canonical_tempdir() -> std::io::Result<(tempfile::TempDir, PathBuf)> {
        let tempdir = tempfile::tempdir()?;
        let root = std::fs::canonicalize(tempdir.path())?;
        Ok((tempdir, root))
    }

    #[test]
    fn program_started_directly() -> std::io::Result<()> {
        let (_tempdir, root) = canonical_tempdir()?;
        let exe = root.join("prog");
        std::fs::write(&exe, b"")?;
        assert_eq!(dirs_of(&exe), vec![root]);
        Ok(())
    }

    #[test]
    fn program_which_does_not_exist() -> std::io::Result<()> {
        let (_tempdir, root) = canonical_tempdir()?;
        assert_eq!(dirs_of(&root.join("prog")), vec![root]);
        Ok(())
    }

    #[test]
    fn bare_program_name_has_no_directory() {
        assert_eq!(dirs_of(Path::new("no-such-program")), Vec::<PathBuf>::new());
    }

    #[cfg(unix)]
    mod with_symlinks {
        use super::*;
        use std::os::unix::fs::symlink;

        /// `<root>/pkg/prog` with the neighbour `<root>/pkg/neighbour`, and
        /// `<root>/bin/prog`, a link to the program. This is how Homebrew
        /// installs a program.
        fn linked_program() -> std::io::Result<(tempfile::TempDir, PathBuf)> {
            let (tempdir, root) = canonical_tempdir()?;
            std::fs::create_dir(root.join("pkg"))?;
            std::fs::create_dir(root.join("bin"))?;
            std::fs::write(root.join("pkg/prog"), b"")?;
            std::fs::write(root.join("pkg/neighbour"), b"")?;
            symlink("../pkg/prog", root.join("bin/prog"))?;
            Ok((tempdir, root))
        }

        #[test]
        fn program_started_through_a_link() -> std::io::Result<()> {
            let (_tempdir, root) = linked_program()?;
            let dirs = dirs_of(&root.join("bin/prog"));
            assert_eq!(dirs, vec![root.join("bin"), root.join("pkg")]);
            assert_eq!(
                find_in(&dirs, Path::new("neighbour")),
                Some(root.join("pkg/neighbour"))
            );
            assert_eq!(find_in(&dirs, Path::new("absent")), None);
            Ok(())
        }

        #[test]
        fn program_started_through_a_chain_of_links() -> std::io::Result<()> {
            let (_tempdir, root) = linked_program()?;
            std::fs::create_dir(root.join("elsewhere"))?;
            symlink(root.join("bin/prog"), root.join("elsewhere/prog"))?;
            assert_eq!(
                dirs_of(&root.join("elsewhere/prog")),
                vec![root.join("elsewhere"), root.join("pkg")]
            );
            Ok(())
        }

        /// Every file is a link into a directory of its own, as Nix and GNU
        /// Stow install them: the neighbour is where the links are.
        #[test]
        fn neighbour_beside_the_link_comes_first() -> std::io::Result<()> {
            let (_tempdir, root) = linked_program()?;
            std::fs::create_dir(root.join("other"))?;
            std::fs::write(root.join("other/neighbour"), b"")?;
            symlink("../other/neighbour", root.join("bin/neighbour"))?;
            let dirs = dirs_of(&root.join("bin/prog"));
            assert_eq!(
                find_in(&dirs, Path::new("neighbour")),
                Some(root.join("bin/neighbour"))
            );
            Ok(())
        }

        /// A link further up the path does not make the directory of a
        /// program, which is itself no link, count twice.
        #[test]
        fn linked_directory_is_listed_once() -> std::io::Result<()> {
            let (_tempdir, root) = linked_program()?;
            symlink("pkg", root.join("pkg-link"))?;
            assert_eq!(
                dirs_of(&root.join("pkg-link/prog")),
                vec![root.join("pkg-link")]
            );
            Ok(())
        }

        /// A directory is not a file to be found, and neither is a link which
        /// points nowhere.
        #[test]
        fn only_files_are_found() -> std::io::Result<()> {
            let (_tempdir, root) = linked_program()?;
            std::fs::create_dir(root.join("pkg/subdir"))?;
            symlink("gone", root.join("pkg/dangling"))?;
            let dirs = dirs_of(&root.join("bin/prog"));
            assert_eq!(find_in(&dirs, Path::new("subdir")), None);
            assert_eq!(find_in(&dirs, Path::new("dangling")), None);
            Ok(())
        }
    }
}
