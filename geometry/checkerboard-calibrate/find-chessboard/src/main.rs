// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: BSD-3-Clause

use clap::Parser;
use image::GenericImageView;

#[derive(Debug, Parser)]
#[command(author, version, about)]
struct CliArgs {
    /// Pattern width (the number of horizontal corners in the image)
    pattern_width: usize,
    /// Pattern height (the number of vertical corners in the image)
    pattern_height: usize,
    /// Input image
    image: std::path::PathBuf,
}

fn main() -> anyhow::Result<()> {
    let args = CliArgs::parse();

    let img = image::open(&args.image)?;

    let (w, h) = img.dimensions();
    let rgb = img.to_rgb8().into_raw();

    let start = std::time::Instant::now();
    let corners = checkerboard_calibrate::chessboard::find_chessboard_corners(
        &rgb,
        w.try_into().unwrap(),
        h.try_into().unwrap(),
        args.pattern_width,
        args.pattern_height,
    );
    let duration = start.elapsed();
    let seconds = duration.as_nanos() as f64 / 1e9;
    println!("# processing duration: {}", seconds);
    if let Some(corners) = corners {
        let corners_yaml = strand_yaml::to_string(&corners)?;
        println!("{}", corners_yaml);
    }
    Ok(())
}
