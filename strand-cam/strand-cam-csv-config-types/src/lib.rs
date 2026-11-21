// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! support YAML frontmatter in .csv files saved by Strand Camera

use serde::{Deserialize, Serialize};
use std::io::BufRead;

// ---- strand-cam csv yaml configuration header -----

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveCfgFview2_0_25 {
    pub name: String,
    pub version: String,
    pub git_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullCfgFview2_0_25 {
    pub app: SaveCfgFview2_0_25,
    #[serde(with = "strand_datetime_conversion::rfc3339")]
    pub created_at: jiff::ZonedDateTime,
    pub csv_rate_limit: Option<f32>,
    pub object_detection_cfg: flydra_feature_detector_types::ImPtDetectCfg,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraCfgFview2_0_26 {
    pub vendor: String,
    pub model: String,
    pub serial: String,
    pub width: u32,
    pub height: u32,
}

// TODO: also have flydratrax variant which saves flydra tracking params
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullCfgFview2_0_26 {
    pub app: SaveCfgFview2_0_25,
    pub camera: CameraCfgFview2_0_26,
    /// When saving started, with the UTC offset of the saving computer.
    #[serde(with = "strand_datetime_conversion::rfc3339")]
    pub created_at: jiff::ZonedDateTime,
    /// The IANA name of the time zone of `created_at`, e.g. `Europe/Berlin`.
    ///
    /// `None` if the saving computer could not name its time zone, and in
    /// files saved before this field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at_time_zone: Option<String>,
    pub csv_rate_limit: Option<f32>,
    pub object_detection_cfg: flydra_feature_detector_types::ImPtDetectCfg,
}

pub fn read_csv_commented_header<R>(
    point_detection_csv_reader: &mut R,
) -> eyre::Result<FullCfgFview2_0_26>
where
    R: BufRead,
{
    enum ReadState {
        Initialized,
        FoundStartHeader,
        Reading(Vec<String>),
        Finished(eyre::Result<Vec<String>>),
        Marker,
    }
    impl ReadState {
        fn parse(&mut self, line1: &str) {
            let line = remove_trailing_newline(line1);
            let mut old = ReadState::Marker;
            std::mem::swap(self, &mut old);
            let next: ReadState = match old {
                ReadState::Initialized => {
                    if line.starts_with('#') {
                        if line == "# -- start of yaml config --" {
                            ReadState::FoundStartHeader
                        } else {
                            ReadState::Initialized
                        }
                    } else {
                        // *self = ReadState::Finished(Err(eyre::eyre!("no header")));
                        ReadState::Finished(Ok(Vec::new()))
                    }
                }
                ReadState::FoundStartHeader => {
                    if line.starts_with('#') {
                        if let Some(stripped) = line.strip_prefix("# ") {
                            ReadState::Reading(vec![stripped.to_string()])
                        } else {
                            ReadState::Finished(Err(eyre::eyre!("unexpected line prefix")))
                        }
                    } else {
                        ReadState::Finished(Err(eyre::eyre!("premature end of headers")))
                    }
                }
                ReadState::Reading(mut vec_lines) => {
                    if line.starts_with('#') {
                        if let Some(stripped) = line.strip_prefix("# ") {
                            if line == "# -- end of yaml config --" {
                                ReadState::Finished(Ok(vec_lines))
                            } else {
                                vec_lines.push(stripped.to_string());
                                ReadState::Reading(vec_lines)
                            }
                        } else {
                            ReadState::Finished(Err(eyre::eyre!("unexpected line prefix")))
                        }
                    } else {
                        ReadState::Finished(Err(eyre::eyre!("premature end of headers")))
                    }
                }
                ReadState::Finished(_) => {
                    ReadState::Finished(Err(eyre::eyre!("parsing after finish")))
                }
                ReadState::Marker => ReadState::Finished(Err(eyre::eyre!("parsing while parsing"))),
            };
            *self = next;
        }
        fn finish(self) -> std::result::Result<Vec<String>, eyre::Error> {
            if let ReadState::Finished(rv) = self {
                rv
            } else {
                Err(eyre::eyre!("premature end of header"))
            }
        }
    }

    let mut state = ReadState::Initialized;
    let mut this_line = String::new();
    loop {
        point_detection_csv_reader.read_line(&mut this_line)?;
        state.parse(&this_line);
        this_line.clear();
        if let ReadState::Finished(_) = &state {
            break;
        }
    }

    let header_lines = state.finish()?;
    let header = header_lines.join("\n");
    let yaml = serde_yaml::from_str(&header)?;
    Ok(StrandCamConfig::from_value(yaml)?.into_latest())
}

pub enum StrandCamConfig {
    FullCfgFview2_0_25(FullCfgFview2_0_25),
    FullCfgFview2_0_26(FullCfgFview2_0_26),
}

impl StrandCamConfig {
    fn from_value(cfg: serde_yaml::Value) -> eyre::Result<StrandCamConfig> {
        match serde_yaml::from_value(cfg.clone()) {
            Ok(cfg26) => Ok(StrandCamConfig::FullCfgFview2_0_26(cfg26)),
            Err(err26) => {
                if let Ok(cfg25) = serde_yaml::from_value(cfg) {
                    Ok(StrandCamConfig::FullCfgFview2_0_25(cfg25))
                } else {
                    // Return parse error for latest version
                    Err(err26.into())
                }
            }
        }
    }

    fn into_latest(self) -> FullCfgFview2_0_26 {
        match self {
            StrandCamConfig::FullCfgFview2_0_25(cfg25) => config25_upgrade(cfg25),
            StrandCamConfig::FullCfgFview2_0_26(cfg26) => cfg26,
        }
    }
}

fn config25_upgrade(orig: FullCfgFview2_0_25) -> FullCfgFview2_0_26 {
    FullCfgFview2_0_26 {
        app: orig.app,
        camera: CameraCfgFview2_0_26 {
            vendor: "default vendor".to_string(),
            model: "default model".to_string(),
            serial: "default serial".to_string(),
            width: 1280,
            height: 1024,
        },
        created_at: orig.created_at,
        created_at_time_zone: None,
        csv_rate_limit: orig.csv_rate_limit,
        object_detection_cfg: orig.object_detection_cfg,
    }
}

fn remove_trailing_newline(line1: &str) -> &str {
    if let Some(stripped) = line1.strip_suffix('\n') {
        stripped
    } else {
        line1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "# -- start of yaml config --
# app:
#   name: strand-cam
#   version: 0.12.0
#   git_hash: abc
# camera:
#   vendor: Basler
#   model: a2A1920
#   serial: '40454395'
#   width: 1920
#   height: 1200
# created_at: 2026-06-25T17:16:03.339709124+02:00
# TIME_ZONE_LINE
# csv_rate_limit: null
# object_detection_cfg: {}
# -- end of yaml config --
";

    #[test]
    fn time_zone_name_is_stored_beside_created_at() {
        let header = HEADER.replace("TIME_ZONE_LINE", "created_at_time_zone: Europe/Berlin");
        let cfg = read_csv_commented_header(&mut header.as_bytes()).unwrap();
        assert_eq!(cfg.created_at_time_zone.as_deref(), Some("Europe/Berlin"));
        assert_eq!(cfg.created_at.offset().seconds(), 7200);

        // The datetime is written as plain RFC 3339.
        let yaml = serde_yaml::to_string(&cfg).unwrap();
        assert!(
            yaml.contains(
                "created_at: 2026-06-25T17:16:03.339709124+02:00\n\
                 created_at_time_zone: Europe/Berlin\n"
            ),
            "{yaml}"
        );
    }

    #[test]
    fn header_without_time_zone_name_is_read() {
        // As saved before the time zone name was stored.
        let header = HEADER.replace("# TIME_ZONE_LINE\n", "");
        let cfg = read_csv_commented_header(&mut header.as_bytes()).unwrap();
        assert_eq!(cfg.created_at_time_zone, None);
        assert_eq!(cfg.created_at.offset().seconds(), 7200);

        let yaml = serde_yaml::to_string(&cfg).unwrap();
        assert!(!yaml.contains("created_at_time_zone"), "{yaml}");
    }
}
