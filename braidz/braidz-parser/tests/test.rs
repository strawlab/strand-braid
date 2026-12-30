// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

const URL_BASE: &str = "https://strawlab-cdn.com/assets/";

fn init() {
    let _ = env_tracing_logger::initiate_logging::<&str>(None, false, None);
}

#[test]
fn test_20201104_174158() -> Result<(), Box<dyn std::error::Error>> {
    // This file was failing.
    const FILE1_FNAME: &str = "20201104_174158.braidz";
    const FILE1_SHA256SUM: &str =
        "d9e742336cf924f378e49055f3a709e52817ed90385c4f777f443952cf0557d6";

    init();

    download_verify::download_verify(
        format!("{}/{}", URL_BASE, FILE1_FNAME).as_str(),
        FILE1_FNAME,
        &download_verify::Hash::Sha256(FILE1_SHA256SUM.into()),
    )?;

    let attr = std::fs::metadata(FILE1_FNAME)?;
    let archive = braidz_parser::braidz_parse_path(FILE1_FNAME)?;
    let summary = braidz_parser::summarize_braidz(&archive, FILE1_FNAME.to_string(), attr.len());

    // The metadata of this file predates the time zone name. It is taken from
    // the textlog, where it agrees with the UTC offset of the recording time.
    let recording_time = summary.metadata.original_recording_time.as_ref().unwrap();
    assert_eq!(recording_time.offset().seconds(), 3600);
    assert_eq!(
        summary.metadata.original_recording_time_zone.as_deref(),
        Some("Europe/Berlin")
    );
    Ok(())
}

#[test]
fn test_20191125_104254() -> Result<(), Box<dyn std::error::Error>> {
    // This file was failing.
    const FILE2_FNAME: &str = "20191125_104254.braidz";
    const FILE2_SHA256SUM: &str =
        "94086e464563416d55dce2615458c81834b63d99a91851afe84db8a8b57019d9";

    init();

    download_verify::download_verify(
        format!("{}/{}", URL_BASE, FILE2_FNAME).as_str(),
        FILE2_FNAME,
        &download_verify::Hash::Sha256(FILE2_SHA256SUM.into()),
    )?;

    let attr = std::fs::metadata(FILE2_FNAME)?;
    let archive = braidz_parser::braidz_parse_path(FILE2_FNAME)?;
    let summary = braidz_parser::summarize_braidz(&archive, FILE2_FNAME.to_string(), attr.len());

    // The metadata of this file predates the time zone name. It is taken from
    // the textlog, where it agrees with the UTC offset of the recording time.
    let recording_time = summary.metadata.original_recording_time.as_ref().unwrap();
    assert_eq!(recording_time.offset().seconds(), 3600);
    assert_eq!(
        summary.metadata.original_recording_time_zone.as_deref(),
        Some("Europe/Berlin")
    );
    Ok(())
}
