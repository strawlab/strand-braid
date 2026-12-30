// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

#![doc = include_str!("../README.md")]

use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// The error when reading YAML.
pub use serde_saphyr::Error;
/// The error when writing YAML.
pub use serde_saphyr::SerializeError;

fn reader_options() -> serde_saphyr::Options {
    serde_saphyr::options! {
        null_as_string: true,
    }
}

fn writer_options() -> serde_saphyr::SerializerOptions {
    serde_saphyr::ser_options! {
        // Do not quote what only YAML 1.1 takes for something other than a
        // string, which for our files means times.
        yaml_12: true,
        // ... but do not start the document with `%YAML 1.2` either.
        no_lang_directive: true,
        // Never fold a long string over several lines.
        folded_wrap_chars: usize::MAX,
    }
}

/// Read a value from YAML text.
pub fn from_str<'de, T: Deserialize<'de>>(yaml: &'de str) -> Result<T, Error> {
    serde_saphyr::from_str_with_options(yaml, reader_options())
}

/// Read a value from YAML in UTF-8.
pub fn from_slice<'de, T: Deserialize<'de>>(yaml: &'de [u8]) -> Result<T, Error> {
    serde_saphyr::from_slice_with_options(yaml, reader_options())
}

/// Read a value from a reader giving YAML.
pub fn from_reader<R: std::io::Read, T: DeserializeOwned>(reader: R) -> Result<T, Error> {
    serde_saphyr::from_reader_with_options(reader, reader_options())
}

/// Write a value as YAML text.
pub fn to_string<T: Serialize>(value: &T) -> Result<String, SerializeError> {
    serde_saphyr::to_string_with_options(value, writer_options())
}

/// Write a value as YAML to a writer.
pub fn to_io_writer<W: std::io::Write, T: Serialize>(
    writer: &mut W,
    value: &T,
) -> Result<(), SerializeError> {
    serde_saphyr::to_io_writer_with_options(writer, value, writer_options())
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Circle {
        x: i16,
        r: u16,
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    enum Shape {
        Everything,
        Circle(Circle),
        Circles(Vec<Circle>),
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    enum Mode {
        Off,
        On,
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Doc {
        time: String,
        name: String,
        mode: Mode,
        rate: Option<f32>,
        shape: Shape,
    }

    fn doc(name: &str, shape: Shape) -> Doc {
        Doc {
            time: "2026-06-25T17:16:03.339709124+02:00".into(),
            name: name.into(),
            mode: Mode::Off,
            rate: None,
            shape,
        }
    }

    /// What `serde_yaml` 0.9 wrote for `doc("left", Shape::Everything)`.
    const WRITTEN_BY_SERDE_YAML_0_9: &str = "\
time: 2026-06-25T17:16:03.339709124+02:00
name: left
mode: Off
rate: null
shape: Everything
";

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn writes_what_serde_yaml_0_9_wrote() -> TestResult {
        let written = super::to_string(&doc("left", Shape::Everything))?;
        assert_eq!(written, WRITTEN_BY_SERDE_YAML_0_9);
        Ok(())
    }

    #[test]
    fn reads_what_serde_yaml_0_9_wrote() -> TestResult {
        let read: Doc = super::from_str(WRITTEN_BY_SERDE_YAML_0_9)?;
        assert_eq!(read, doc("left", Shape::Everything));

        // An enum variant with data was a tag, ...
        let tagged = WRITTEN_BY_SERDE_YAML_0_9
            .replace("shape: Everything\n", "shape: !Circle\n  x: -3\n  r: 5\n");
        let read: Doc = super::from_str(&tagged)?;
        assert_eq!(read.shape, Shape::Circle(Circle { x: -3, r: 5 }));
        let tagged = WRITTEN_BY_SERDE_YAML_0_9.replace(
            "shape: Everything\n",
            "shape: !Circles\n- x: -3\n  r: 5\n- x: 4\n  r: 6\n",
        );
        let read: Doc = super::from_str(&tagged)?;
        assert_eq!(
            read.shape,
            Shape::Circles(vec![Circle { x: -3, r: 5 }, Circle { x: 4, r: 6 }])
        );

        // ... or, with `serde_yaml::with::singleton_map`, a map.
        let map = WRITTEN_BY_SERDE_YAML_0_9.replace(
            "shape: Everything\n",
            "shape:\n  Circle:\n    x: -3\n    r: 5\n",
        );
        let read: Doc = super::from_str(&map)?;
        assert_eq!(read.shape, Shape::Circle(Circle { x: -3, r: 5 }));
        Ok(())
    }

    #[test]
    fn variant_with_data_is_written_as_a_map() -> TestResult {
        let written = super::to_string(&doc("left", Shape::Circle(Circle { x: -3, r: 5 })))?;
        let expected = WRITTEN_BY_SERDE_YAML_0_9.replace(
            "shape: Everything\n",
            "shape:\n  Circle:\n    x: -3\n    r: 5\n",
        );
        assert_eq!(written, expected);

        let circles = Shape::Circles(vec![Circle { x: -3, r: 5 }, Circle { x: 4, r: 6 }]);
        let written = super::to_string(&doc("left", circles))?;
        let expected = WRITTEN_BY_SERDE_YAML_0_9.replace(
            "shape: Everything\n",
            "shape:\n  Circles:\n  - x: -3\n    r: 5\n  - x: 4\n    r: 6\n",
        );
        assert_eq!(written, expected);
        Ok(())
    }

    #[test]
    fn reads_what_serde_yaml_0_8_wrote() -> TestResult {
        // As in the header of a `.csv` file saved by Strand Camera in 2019.
        let yaml = "---\ntime: \"2019-11-22T10:35:00.878344154+01:00\"\nname: \"22448739\"\n\
                    mode: Off\nrate: ~\nshape:\n  Circle:\n    x: 1\n    r: 2\n";
        let read: Doc = super::from_str(yaml)?;
        assert_eq!(read.time, "2019-11-22T10:35:00.878344154+01:00");
        assert_eq!(read.name, "22448739");
        assert_eq!(read.rate, None);
        assert_eq!(read.shape, Shape::Circle(Circle { x: 1, r: 2 }));
        Ok(())
    }

    /// A string is quoted where it would otherwise be read as something else,
    /// and only there.
    #[test]
    fn strings_are_quoted_only_where_needed() -> TestResult {
        for (name, written) in [
            ("Basler-40454395", "Basler-40454395"),
            (
                "5e9d3b9ac39cecc5328ffd71890f321c9c1addce",
                "5e9d3b9ac39cecc5328ffd71890f321c9c1addce",
            ),
            ("Europe/Berlin", "Europe/Berlin"),
            ("W. Europe Standard Time", "W. Europe Standard Time"),
            ("1234567", "\"1234567\""),
            ("5e9", "\"5e9\""),
            ("true", "\"true\""),
            ("null", "\"null\""),
            ("~", "\"~\""),
            ("", "\"\""),
            ("Basler 1234: left", "\"Basler 1234: left\""),
            ("- dash", "\"- dash\""),
            ("two\nlines", "|-\n  two\n  lines"),
        ] {
            let text = super::to_string(&doc(name, Shape::Everything))?;
            let expected =
                WRITTEN_BY_SERDE_YAML_0_9.replace("name: left", &format!("name: {written}"));
            assert_eq!(text, expected, "writing {name:?}");
            let read: Doc = super::from_str(&text)?;
            assert_eq!(read.name, name, "reading back {name:?}");
        }
        Ok(())
    }

    #[test]
    fn long_string_stays_on_one_line() -> TestResult {
        let long = "word ".repeat(100);
        let text = super::to_string(&doc(long.trim_end(), Shape::Everything))?;
        assert_eq!(text.lines().count(), 5, "{text}");
        let read: Doc = super::from_str(&text)?;
        assert_eq!(read.name, long.trim_end());
        Ok(())
    }

    /// As `serde_yaml` did, and unlike `serde-saphyr` by default.
    #[test]
    fn null_is_read_into_a_string_as_its_text() -> TestResult {
        for (written, read) in [("", ""), ("~", "~"), ("null", "null")] {
            let yaml = WRITTEN_BY_SERDE_YAML_0_9.replace("name: left", &format!("name: {written}"));
            let doc: Doc = super::from_str(&yaml)?;
            assert_eq!(doc.name, read, "reading {written:?}");
            // An optional value is absent for the same spellings.
            let yaml = WRITTEN_BY_SERDE_YAML_0_9.replace("rate: null", &format!("rate: {written}"));
            let doc: Doc = super::from_str(&yaml)?;
            assert_eq!(doc.rate, None, "reading {written:?}");
        }
        Ok(())
    }

    #[test]
    fn float_with_exponent_has_a_decimal_point() -> TestResult {
        assert_eq!(super::to_string(&1e-7_f64)?, "1.0e-7\n");
        assert_eq!(super::to_string(&0.01_f32)?, "0.01\n");
        assert_eq!(super::to_string(&3.0_f32)?, "3.0\n");
        // Both spellings are read.
        assert_eq!(super::from_str::<f64>("1e-7")?, 1e-7);
        assert_eq!(super::from_str::<f64>("1.0e-7")?, 1e-7);
        Ok(())
    }

    #[test]
    fn reader_and_slice_read_as_str_does() -> TestResult {
        let expected = doc("left", Shape::Everything);
        let bytes = WRITTEN_BY_SERDE_YAML_0_9.as_bytes();
        assert_eq!(super::from_slice::<Doc>(bytes)?, expected);
        assert_eq!(super::from_reader::<_, Doc>(bytes)?, expected);
        let mut written = Vec::new();
        super::to_io_writer(&mut written, &expected)?;
        assert_eq!(written, bytes);
        Ok(())
    }
}
