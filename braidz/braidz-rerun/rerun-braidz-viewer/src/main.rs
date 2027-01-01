// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{env, path::Path, process::Command};

use eyre::{Result, WrapErr, ensure};
use re_build_info::CrateVersion;

fn check_version(output: &str) -> Result<()> {
    let viewer = CrateVersion::try_parse_from_build_info_string(output)?;
    let sdk = CrateVersion::LOCAL;
    ensure!(
        viewer.is_compatible_with(sdk),
        "Rerun {viewer} is incompatible with SDK {sdk}"
    );
    Ok(())
}

fn main() -> Result<()> {
    let sdk = CrateVersion::LOCAL;
    let install = format!(
        "Download the rerun-cli binary for your platform from \
         https://github.com/rerun-io/rerun/releases/tag/{sdk} and install it as \
         rerun{} on PATH",
        env::consts::EXE_SUFFIX
    );
    let output = Command::new("rerun")
        .arg("--version")
        .output()
        .wrap_err_with(|| install.clone())?;
    ensure!(output.status.success(), "rerun --version failed. {install}");
    check_version(&String::from_utf8_lossy(&output.stdout)).wrap_err(install)?;

    // Make the companion importer discoverable even when the portable
    // distribution is launched by absolute path.
    let exe = env::current_exe()?;
    let dir = exe.parent().expect("executable has a parent directory");
    let importer = dir.join(format!("rerun-importer-braidz{}", env::consts::EXE_SUFFIX));
    ensure!(importer.is_file(), "Missing {}", importer.display());
    let path = env::var_os("PATH").unwrap_or_default();
    let paths = env::split_paths(&path).chain(std::iter::once(dir.to_owned()));
    let mut viewer = Command::new("rerun");
    viewer.env("PATH", env::join_paths(paths)?);
    let args: Vec<_> = env::args_os().skip(1).collect();
    // A file opened from the desktop should leave the live tracking port free.
    if let [file] = args.as_slice()
        && Path::new(file)
            .extension()
            .is_some_and(|ext| ext == "braidz")
    {
        viewer.arg("--port=0");
    }
    let status = viewer.args(args).status()?;
    ensure!(status.success(), "Rerun exited with {status}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_installed_viewer_against_sdk() {
        let sdk = CrateVersion::LOCAL;
        check_version(&format!(
            "rerun-cli {sdk} (native_viewer)\nVideo features: av1"
        ))
        .unwrap();
        assert!(check_version("rerun-cli 0.33.0").is_err());
        assert!(check_version("unknown").is_err());
    }
}
