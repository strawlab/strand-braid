// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{Error, Result};

/// A line of a Pylon Feature Stream which sets a node.
struct PfsNode {
    key: String,
    /// The selectors for which this value is, such as
    /// `{TriggerSelector=FrameStart}`. Pylon 26 writes these. Pylon 7 instead
    /// writes a line that sets the selector before the line with the value.
    selectors: Vec<String>,
    value: String,
}

/// cache for Pylon Feature Stream
pub(crate) struct PfsCache {
    headers: Vec<String>,
    /// All nodes, with preserved order.
    nodes: Vec<PfsNode>,
    /// Whether there is a single key per PFS
    strict: bool,
}

impl PfsCache {
    pub(crate) fn new_from_string(settings: String) -> Result<Self> {
        // I could not find any documentation about the PFS (Pylon Feature
        // System) format, so this is all a guess.
        let mut headers: Vec<String> = Default::default();
        let mut nodes: Vec<PfsNode> = Default::default();
        let mut header_done = false;
        let mut key_unique_check = std::collections::BTreeSet::new();
        for line in settings.lines() {
            let mut elements: Vec<String> = line.split('\t').map(Into::into).collect();
            if !header_done {
                if elements.len() == 1 || elements[0].starts_with('#') {
                    headers.push(line.to_string());
                    continue;
                } else {
                    header_done = true
                }
            }

            // The first element is the key, the last one the value, and any
            // between them are selectors.
            let (Some(value), true) = (elements.pop(), !elements.is_empty()) else {
                return Err(Error::OtherError {
                    msg: format!("expected key and value in PFS line: {line}"),
                });
            };
            let key = elements.remove(0);
            key_unique_check.insert(key.clone());
            nodes.push(PfsNode {
                key,
                selectors: elements,
                value,
            });
        }

        let strict = key_unique_check.len() == nodes.len();

        Ok(Self {
            headers,
            nodes,
            strict,
        })
    }
    pub(crate) fn to_header_string(&self) -> String {
        // Again, I could not find any documentation about the PFS (Pylon
        // Feature System) format, so this is all a guess.
        let mut out_lines = self.headers.clone();
        for node in self.nodes.iter() {
            let mut elements = vec![node.key.as_str()];
            elements.extend(node.selectors.iter().map(String::as_str));
            elements.push(&node.value);
            out_lines.push(elements.join("\t"));
        }
        out_lines.join("\n")
    }
    /// Whether `selector`, such as `{TriggerSelector=FrameStart}`, is what is
    /// selected now.
    fn is_selected(&self, selector: &str) -> bool {
        let Some((key, value)) = selector
            .strip_prefix('{')
            .and_then(|s| s.strip_suffix('}'))
            .and_then(|s| s.split_once('='))
        else {
            return false;
        };
        self.nodes
            .iter()
            .any(|node| node.key == key && node.selectors.is_empty() && node.value == value)
    }
    pub(crate) fn update(&mut self, key: &str, value: String) {
        let mut found = false;
        for i in 0..self.nodes.len() {
            let node = &self.nodes[i];
            if node.key == key && node.selectors.iter().all(|s| self.is_selected(s)) {
                if found && self.strict {
                    panic!("Key \"{}\" exists more than once in PFS.", key);
                }
                found = true;
                self.nodes[i].value = value.clone();
            }
        }
        if !found {
            tracing::warn!(
                "Attemped to store {}:{} to cache, but key not in cache.",
                key,
                value,
            );
        }
    }
}

pub(crate) trait PfsTrackedIntegerNode {
    fn set_value_pfs(
        &mut self,
        pfs: &mut PfsCache,
        new_value: i64,
    ) -> pylon_shimload::PylonResult<()>;
}

impl PfsTrackedIntegerNode for pylon_shimload::IntegerNode<'_> {
    fn set_value_pfs(
        &mut self,
        pfs: &mut PfsCache,
        new_value: i64,
    ) -> pylon_shimload::PylonResult<()> {
        self.set_value(new_value)?;
        pfs.update(self.name(), new_value.to_string());
        Ok(())
    }
}

pub(crate) trait PfsTrackedEnumNode {
    fn set_value_pfs(
        &mut self,
        pfs: &mut PfsCache,
        new_value: &str,
    ) -> pylon_shimload::PylonResult<()>;
}

impl PfsTrackedEnumNode for pylon_shimload::EnumNode<'_> {
    fn set_value_pfs(
        &mut self,
        pfs: &mut PfsCache,
        new_value: &str,
    ) -> pylon_shimload::PylonResult<()> {
        self.set_value(new_value)?;
        pfs.update(self.name(), new_value.to_string());
        Ok(())
    }
}

pub(crate) trait PfsTrackedFloatNode {
    fn set_value_pfs(
        &mut self,
        pfs: &mut PfsCache,
        new_value: f64,
    ) -> pylon_shimload::PylonResult<()>;
}

impl PfsTrackedFloatNode for pylon_shimload::FloatNode<'_> {
    fn set_value_pfs(
        &mut self,
        pfs: &mut PfsCache,
        new_value: f64,
    ) -> pylon_shimload::PylonResult<()> {
        self.set_value(new_value)?;
        pfs.update(self.name(), float_to_str(new_value));
        Ok(())
    }
}

/// Convert a float to a string with a minimum precision of 1.
///
/// This ensures at least a ".0" at the end to allow distinguishing this is a
/// float (from an int).
fn float_to_str(val: f64) -> String {
    let orig = format!("{}", val);
    if orig.contains('.') {
        orig
    } else {
        format!("{}.0", orig)
    }
}

#[test]
fn test_float_to_str() {
    assert_eq!(&float_to_str(0f64), "0.0");
    assert_eq!(&float_to_str(10.0), "10.0");
    assert_eq!(&float_to_str(10.000001), "10.000001");
}

pub(crate) trait PfsTrackedBooleanNode {
    fn set_value_pfs(
        &mut self,
        pfs: &mut PfsCache,
        new_value: bool,
    ) -> pylon_shimload::PylonResult<()>;
}

impl PfsTrackedBooleanNode for pylon_shimload::BooleanNode<'_> {
    fn set_value_pfs(
        &mut self,
        pfs: &mut PfsCache,
        new_value: bool,
    ) -> pylon_shimload::PylonResult<()> {
        self.set_value(new_value)?;
        pfs.update(self.name(), format!("{}", new_value as i8)); // make '0' or '1'
        Ok(())
    }
}

#[cfg(test)]
mod pfs_tests {
    use super::PfsCache;

    /// Pylon 7 sets the selector and then the value.
    #[test]
    fn pylon_7_format() -> anyhow::Result<()> {
        let pfs = "# {05D8C294}\n# GenApi persistence file (version 3.1.0)\nWidth\t640\n\
            ImageFilename\t\nTriggerSelector\tFrameStart\nTriggerMode\tOff";
        let mut cache = PfsCache::new_from_string(pfs.into())?;
        assert_eq!(cache.to_header_string(), pfs);
        cache.update("TriggerMode", "On".into());
        assert_eq!(
            cache.to_header_string(),
            pfs.replace("TriggerMode\tOff", "TriggerMode\tOn")
        );
        Ok(())
    }

    /// Pylon 26 has the selectors in the line with the value.
    #[test]
    fn pylon_26_format() -> anyhow::Result<()> {
        let pfs = "# {05D8C294}\n# GenApi persistence file (version 3.5.0)\nWidth\t640\n\
            TriggerMode\t{TriggerSelector=FrameBurstStart}\tOff\n\
            TriggerMode\t{TriggerSelector=FrameStart}\tOff\n\
            TriggerSelector\tFrameStart\n\
            Value\t{ASelector=A}\t{BSelector=B}\t1.0";
        let mut cache = PfsCache::new_from_string(pfs.into())?;
        assert_eq!(cache.to_header_string(), pfs);

        // Only the value for what is selected changes.
        cache.update("TriggerMode", "On".into());
        let expected = pfs.replace(
            "{TriggerSelector=FrameStart}\tOff",
            "{TriggerSelector=FrameStart}\tOn",
        );
        assert_eq!(cache.to_header_string(), expected);
        cache.update("TriggerSelector", "FrameBurstStart".into());
        cache.update("TriggerMode", "On".into());
        assert_eq!(
            cache.to_header_string(),
            pfs.replace("}\tOff", "}\tOn").replace(
                "TriggerSelector\tFrameStart",
                "TriggerSelector\tFrameBurstStart"
            )
        );
        Ok(())
    }

    #[test]
    fn line_without_value_is_an_error() {
        assert!(PfsCache::new_from_string("Width\t640\nHeight".into()).is_err());
    }
}
