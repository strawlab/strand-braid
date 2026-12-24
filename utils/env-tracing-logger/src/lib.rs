// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use time::{UtcOffset, format_description::well_known::Iso8601};
use tracing_subscriber::{
    filter::{EnvFilter, ParseError},
    fmt::{self, time::OffsetTime},
    layer::SubscriberExt,
};

struct Guard {}

impl Drop for Guard {
    fn drop(&mut self) {}
}

/// The filter deciding which messages are logged.
///
/// `rust_log` is the value of the `RUST_LOG` environment variable, if it is
/// set. It then decides alone, also when it is empty or malformed. Otherwise
/// `default_filter`, written like a value of `RUST_LOG`, decides. With
/// neither, only errors are logged.
fn env_filter(
    rust_log: Option<&str>,
    default_filter: Option<&str>,
) -> Result<EnvFilter, ParseError> {
    match (rust_log, default_filter) {
        (None, Some(default_filter)) => EnvFilter::try_new(default_filter),
        // This is what `EnvFilter::from_default_env()` does.
        (rust_log, _) => Ok(EnvFilter::new(rust_log.unwrap_or_default())),
    }
}

/// Start logging to the console what the `RUST_LOG` environment variable
/// selects. If it is not set, only errors are logged.
pub fn init() -> impl Drop {
    initiate_logging::<&str>(None, false, None).unwrap()
}

/// Start logging to the console what the `RUST_LOG` environment variable
/// selects or, if it is not set, what `default_filter` selects.
///
/// `default_filter` is written like a value of `RUST_LOG`, for example `info`
/// or `my_crate=info,warn`.
pub fn init_with_default(default_filter: &str) -> impl Drop {
    initiate_logging::<&str>(None, false, Some(default_filter)).unwrap()
}

/// Start logging to file and console, both optional.
///
/// The `RUST_LOG` environment variable selects what is logged. If it is not
/// set, `default_filter` does, which is written like a value of `RUST_LOG`.
/// With neither, only errors are logged.
pub fn initiate_logging<P: AsRef<std::path::Path>>(
    path: Option<P>,
    disable_console: bool,
    default_filter: Option<&str>,
) -> Result<impl Drop, Box<dyn std::error::Error + Send + Sync + 'static>> {
    let rust_log =
        std::env::var_os(EnvFilter::DEFAULT_ENV).map(|v| v.into_string().unwrap_or_default());
    let filter = env_filter(rust_log.as_deref(), default_filter)?;

    // Create a fixed offset time formatter based on the timezone at the
    // time this line of code runs.
    let timer = OffsetTime::new(
        UtcOffset::from_whole_seconds(jiff::ZonedDateTime::now().offset().seconds())?,
        Iso8601::DEFAULT,
    );

    let file_layer = if let Some(path) = &path {
        let file = std::fs::File::create(path)?;
        let file_writer = std::sync::Mutex::new(file);
        Some(
            fmt::layer()
                .with_timer(timer.clone())
                .with_writer(file_writer)
                .with_ansi(false)
                .with_file(true)
                .with_line_number(true),
        )
    } else {
        None
    };

    let console_layer = if disable_console {
        None
    } else {
        let with_ansi = cfg_select! {
            target_os = "windows" => match ansi_term::enable_ansi_support() {
                Ok(_) => true,
                Err(code) => {
                    tracing::error!("Failed setting windows ansi: {code}");
                    false
                }
            },
            _ => true,
        };

        Some(
            fmt::layer()
                .with_timer(timer)
                .with_ansi(with_ansi)
                .with_file(true)
                .with_line_number(true),
        )
    };

    let collector = tracing_subscriber::registry()
        .with(file_layer)
        .with(console_layer)
        .with(filter);
    tracing::subscriber::set_global_default(collector)?;

    let log_var = match &rust_log {
        Some(var) => format!(" with RUST_LOG=\"{var}\"."),
        None => ".".to_string(),
    };

    if let Some(path) = &path {
        tracing::debug!(
            "Logging initiated to file \"{}\"{log_var}",
            path.as_ref().display(),
        );
    }

    if !disable_console {
        tracing::debug!("Logging initiated to console{log_var}",);
    }

    Ok(Guard {})
}

#[cfg(test)]
mod tests {
    use super::env_filter;
    use tracing_subscriber::filter::LevelFilter;

    fn max_level(rust_log: Option<&str>, default_filter: Option<&str>) -> Option<LevelFilter> {
        env_filter(rust_log, default_filter)
            .unwrap()
            .max_level_hint()
    }

    #[test]
    fn default_filter_applies_only_without_rust_log() {
        assert_eq!(max_level(None, None), Some(LevelFilter::ERROR));
        assert_eq!(max_level(None, Some("info")), Some(LevelFilter::INFO));
        assert_eq!(
            max_level(None, Some("my_crate=debug,warn")),
            Some(LevelFilter::DEBUG)
        );

        assert_eq!(max_level(Some("warn"), None), Some(LevelFilter::WARN));
        assert_eq!(
            max_level(Some("warn"), Some("info")),
            Some(LevelFilter::WARN)
        );
        // A `RUST_LOG` which is set but empty is not replaced by the default.
        assert_eq!(max_level(Some(""), Some("info")), Some(LevelFilter::ERROR));
    }

    #[test]
    fn malformed_default_filter_is_an_error() {
        assert!(env_filter(None, Some("my_crate=no-such-level")).is_err());
    }
}
