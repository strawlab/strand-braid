// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

use eyre::WrapErr;

use braid_offline::pick_csvgz_or_csv;

/// unzip the zip archive `src` into the destination `dest`.
///
/// The destination is created if it does not already exist.
fn unzip_into<P, Q>(src: P, dest: Q) -> Result<(), eyre::Report>
where
    P: AsRef<Path>,
    Q: AsRef<Path>,
{
    let reader = std::fs::File::open(&src)?;
    let reader = std::io::BufReader::new(reader);
    let mut zip = zip::ZipArchive::new(reader)?;

    std::fs::create_dir_all(&dest)?;

    for i in 0..zip.len() {
        let mut file = zip.by_index(i)?;

        let out_name = dest.as_ref().join(&*file.name()?);

        if file.is_dir() {
            std::fs::create_dir_all(&out_name)?;
        } else {
            assert!(file.is_file());
            let out_fd = std::fs::File::create(out_name)?;
            let mut out_fd = std::io::BufWriter::new(out_fd);

            std::io::copy(&mut file, &mut out_fd)?;
        }
    }
    Ok(())
}

fn move_path<P, Q>(src: P, dest: Q) -> Result<(), eyre::Report>
where
    P: AsRef<Path>,
    Q: AsRef<Path>,
{
    if !src.as_ref().exists() {
        return Err(eyre::eyre!("source does not exist"));
    }
    if src.as_ref().is_dir() {
        let mut options = fs_extra::dir::CopyOptions::new();
        options.overwrite = true;
        options.copy_inside = true;
        fs_extra::dir::move_dir(src, dest, &options)
            .map_err(|e| eyre::eyre!("move dir failed: {} {:?}", e, e))?;
        Ok(())
    } else {
        match std::fs::rename(&src, &dest) {
            Ok(()) => Ok(()),
            Err(e) => {
                if e.raw_os_error() == Some(18) {
                    // "Invalid cross-device link"
                    std::fs::copy(&src, &dest)
                        .map_err(|e| eyre::eyre!("copy file failed: {} {:?}", e, e))?;
                    std::fs::remove_file(&src)
                        .map_err(|e| eyre::eyre!("remove file failed: {} {:?}", e, e))?;
                    Ok(())
                } else {
                    Err(eyre::eyre!("rename file failed: {} {:?}", e, e))
                }
            }
        }
    }
}

// Check this before the HDF5 conversion, which can fill gaps with NaN rows.
fn check_frame_continuity(dir: &Path) -> eyre::Result<()> {
    let path = dir.join(braid_types::KALMAN_ESTIMATES_CSV_FNAME);
    let mut reader = csv::Reader::from_reader(pick_csvgz_or_csv(&path)?);
    let mut last_frame = std::collections::HashMap::new();
    for row in reader.deserialize::<braid_types::KalmanEstimatesRow>() {
        let row = row?;
        if let Some(previous) = last_frame.insert(row.obj_id, row.frame.0) {
            eyre::ensure!(
                row.frame.0.checked_sub(previous) == Some(1),
                "nonconsecutive frames for object {}: {previous} then {}",
                row.obj_id,
                row.frame
            );
        }
    }
    Ok(())
}

fn run_python(script: &str, inputs: &[&Path]) -> eyre::Result<()> {
    let output = Command::new("python")
        .arg(script)
        .args(inputs)
        .output()
        .wrap_err_with(|| format!("running {script} on {inputs:?}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    eyre::ensure!(
        output.status.success(),
        "{script} failed for {inputs:?} ({})\nstdout: {stdout}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    print!("{stdout}");
    Ok(())
}

/// Convert `src` to `dest`. This will delete `src`.
fn convert_csvdir_to_flydra1_mainbrain_h5<P, Q>(src: P, dest: Q) -> Result<(), eyre::Report>
where
    P: AsRef<Path>,
    Q: AsRef<Path>,
{
    // The converter appends ".h5" to the full input directory name.
    let out_loc = src.as_ref().with_added_extension("h5");

    if out_loc.exists() {
        println!("deleting pre-existing destination {}", out_loc.display());
        std::fs::remove_file(&out_loc)?;
    }

    println!(
        "converting dir {} -> {}",
        src.as_ref().display(),
        out_loc.display()
    );

    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/user-docs/scripts/convert_braidz_to_flydra_h5.py"
    );
    run_python(script, &[src.as_ref()])?;

    eyre::ensure!(
        out_loc.is_file(),
        "missing HDF5 output {}",
        out_loc.display()
    );
    if out_loc != dest.as_ref() {
        if dest.as_ref().exists() {
            println!(
                "deleting pre-existing destination {}",
                dest.as_ref().display()
            );
            std::fs::remove_file(dest.as_ref())?;
        }

        println!(
            "moving path {} -> {}",
            out_loc.to_string_lossy(),
            dest.as_ref().display()
        );

        move_path(&out_loc, dest)?;
    }

    if src.as_ref().exists() {
        eyre::bail!("src still exists after successful conversion.")
    }

    Ok(())
}

// The python script doesn't save this but we want it, so add it here.
fn add_metadata_to_csvdir<P>(dest_dir: P) -> Result<(), eyre::Report>
where
    P: AsRef<Path>,
{
    let braid_metadata_path = dest_dir
        .as_ref()
        .to_path_buf()
        .join(braid_types::BRAID_METADATA_YML_FNAME);

    let metadata = braidz_types::BraidMetadata {
        schema: braid_types::BRAID_SCHEMA, // BraidMetadataSchemaTag
        git_revision: env!("GIT_HASH").to_string(),
        original_recording_time: None,
        original_recording_time_zone: None,
        save_empty_data2d: false, // We do filtering below, but is this correct?
        saving_program_name: env!("CARGO_PKG_NAME").to_string(),
        saving_time: None,
        ptp_utc_offset_secs: None,
    };
    let metadata_buf = strand_yaml::to_string(&metadata)?;

    let mut fd = std::fs::File::create(braid_metadata_path)?;
    fd.write_all(metadata_buf.as_bytes())?;

    Ok(())
}

fn convert_flydra1_mainbrain_h5_to_braidz_dir<P, Q>(src: P, dest: Q) -> Result<(), eyre::Report>
where
    P: AsRef<Path>,
    Q: AsRef<Path>,
{
    // Compute the output location of the script by stripping the extension.
    let stem = src
        .as_ref()
        .file_stem()
        .ok_or_else(|| eyre::eyre!("no file stem"))?;
    let parent = src
        .as_ref()
        .parent()
        .ok_or_else(|| eyre::eyre!("no file parent"))?;

    let mut out_loc = PathBuf::from(parent);
    out_loc.push(stem);

    println!(
        "converting file {} -> {}",
        src.as_ref().display(),
        out_loc.to_string_lossy()
    );

    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/user-docs/scripts/export_h5_to_csv.py"
    );
    run_python(script, &[src.as_ref()])?;

    if out_loc.exists() {
        eyre::ensure!(
            out_loc.is_dir(),
            "expected a directory at {}",
            out_loc.display()
        );
        if dest.as_ref().exists() {
            println!(
                "deleting pre-existing destination {}",
                dest.as_ref().display()
            );
            std::fs::remove_dir_all(dest.as_ref())?;
        }

        println!(
            "moving path {} -> {}",
            out_loc.to_string_lossy(),
            dest.as_ref().display()
        );

        move_path(&out_loc, &dest)?;
    }

    // Add metadata file
    add_metadata_to_csvdir(&dest)?;

    Ok(())
}

#[cfg(test)]
async fn run_test(src: &str) -> eyre::Result<()> {
    let output_root = tempfile::tempdir()?;
    let untracked_dir = output_root.path().join("untracked.braid");
    convert_flydra1_mainbrain_h5_to_braidz_dir(src, &untracked_dir).context(format!(
        "reading {} and saving to {}",
        src,
        untracked_dir.display()
    ))?;

    let output_braidz = output_root.path().join("output.braidz");

    let expected_fps = None;

    let tracking_params = braid_types::default_tracking_params_full_3d();
    println!("tracking with default 3D tracking parameters");

    let data_src = braidz_parser::incremental_parser::IncrementalParser::open_dir(&untracked_dir)
        .wrap_err_with(|| format!("opening {}", untracked_dir.display()))?;
    let data_src = data_src
        .parse_basics()
        .with_context(|| format!("While reading dir: {}", untracked_dir.display()))?;

    let save_performance_histograms = true;

    braid_offline::kalmanize(
        data_src,
        &output_braidz,
        expected_fps,
        tracking_params,
        braid_offline::KalmanizeOptions::default(),
        save_performance_histograms,
        &format!("{}:{}", file!(), line!()),
        true,
        None,
        None,
    )
    .await?;
    println!("done tracking");

    // expand .braidz file into /<root>/expanded.braid directory
    let tracked_dir = output_root.path().join("expanded.braid");
    unzip_into(output_braidz, &tracked_dir)?;

    check_frame_continuity(&tracked_dir)
        .wrap_err_with(|| format!("checking frame continuity for {src}"))?;

    let tracked_h5 = tracked_dir.with_extension("h5");
    convert_csvdir_to_flydra1_mainbrain_h5(&tracked_dir, &tracked_h5).context(format!(
        "reading {} and saving to {}",
        tracked_dir.display(),
        tracked_h5.display()
    ))?;

    run_python(
        concat!(env!("CARGO_MANIFEST_DIR"), "/test_data/compare_flydra.py"),
        &[Path::new(src), &tracked_h5],
    )
}

#[ignore] // Ignore this test because it requires python and flydra.
#[tokio::test]
async fn test_braid_vs_old_flydra() -> eyre::Result<()> {
    const FNAME: &str = "sample_datafile-v0.4.28.h5";
    const URL_BASE: &str = "https://strawlab-cdn.com/assets";
    const SHA256SUM: &str = "badef11e30d2fd24b6727a4dab384741cdef317e3dd038debf0f1f8eb6f2e2b0";

    let local_fname = format!("scratch/{}", FNAME);

    download_verify::download_verify(
        format!("{}/{}", URL_BASE, FNAME).as_str(),
        &local_fname,
        &download_verify::Hash::Sha256(SHA256SUM.into()),
    )?;

    run_test(&local_fname).await
}

#[ignore] // Ignore this test because it requires python and flydra.
#[tokio::test]
async fn test_braid_vs_old_flydra_with_water() -> eyre::Result<()> {
    const FNAME: &str = "20160527_163937.mainbrain-short.h5";
    const URL_BASE: &str = "https://strawlab-cdn.com/assets";
    const SHA256SUM: &str = "7a63749cea63853ad1b9b2f6c32c087459a7be52aaef8730b0a41f00c5807d1b";
    // let _ = env_logger::builder().is_test(true).try_init();
    // let _tracing_guard: Box<dyn Drop> = match env_tracing_logger::init_result() {
    //     Ok(g) => Box::new(g),
    //     Err((g, _err)) => Box::new(g),
    // };

    let local_fname = format!("scratch/{}", FNAME);

    download_verify::download_verify(
        format!("{}/{}", URL_BASE, FNAME).as_str(),
        &local_fname,
        &download_verify::Hash::Sha256(SHA256SUM.into()),
    )?;

    run_test(&local_fname).await
}
