// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use clap::Parser;
use eyre::{self as anyhow, Context};

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
pub struct Cli {
    /// CSV file with April Tags 3D fiducial coordinates.
    pub apriltags_3d_fiducial_coords: camino::Utf8PathBuf,

    /// YAML file with camera intrinsics.
    pub intrinsics_yaml: camino::Utf8PathBuf,

    /// JPEG image with april tags which will be detected.
    ///
    /// This is typically the JPEG saved alongside
    /// the flytrax CSV file.
    pub image_filename: camino::Utf8PathBuf,

    /// CSV data from the experiment.
    pub flytrax_csv: camino::Utf8PathBuf,

    /// Calibration XML output filename.
    pub output_xml: camino::Utf8PathBuf,
}

impl Cli {
    fn into_args(
        self,
    ) -> anyhow::Result<(
        flytrax_apriltags_calibration::ComputeExtrinsicsArgs,
        camino::Utf8PathBuf,
    )> {
        let Cli {
            apriltags_3d_fiducial_coords,
            intrinsics_yaml,
            image_filename,
            flytrax_csv,
            output_xml,
        } = self;

        let intrinsics_file = std::fs::File::open(&intrinsics_yaml)
            .with_context(|| format!("opening {intrinsics_yaml}"))?;

        let intrinsics = opencv_ros_camera::from_ros_yaml(intrinsics_file)
            .with_context(|| format!("while parsing {intrinsics_yaml}"))?;

        Ok((
            flytrax_apriltags_calibration::ComputeExtrinsicsArgs {
                apriltags_3d_fiducial_coords,
                intrinsics,
                image_filename,
                flytrax_csv,
            },
            output_xml,
        ))
    }
}

fn main() -> anyhow::Result<()> {
    env_tracing_logger::init();
    let cli = Cli::parse();
    let (args, output_xml) = cli.into_args()?;
    let cal = flytrax_apriltags_calibration::compute_extrinsics(&args)?;

    flytrax_apriltags_calibration::save_cal_result_to_xml(&output_xml, &cal)?;

    let output_png_fname = {
        let s = output_xml.as_str();
        let stripped = s.strip_suffix(".xml").unwrap().to_string();
        camino::Utf8PathBuf::from(stripped + "_apriltag_detections.png")
    };
    flytrax_apriltags_calibration::save_cal_png_image(output_png_fname, &cal)?;

    Ok(())
}
