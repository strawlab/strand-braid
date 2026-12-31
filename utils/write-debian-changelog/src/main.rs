// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! simple and hacky CLI program to print a debian changelog

fn debian_upstream_version(version: &str) -> String {
    // The published 1.0.0-rc.N-1 packages sort after 1.0.0-1 in dpkg.
    // An extra component lets those installations upgrade to 1.0.0.
    if version == "1.0.0" {
        return "1.0.0.0".to_owned();
    }

    // Debian sorts '~' before the end of the corresponding stable version.
    version.replacen("-rc.", "~rc.", 1)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let package = args.next().unwrap();
    let distribution = args.next().unwrap();
    let version = debian_upstream_version(env!("CARGO_PKG_VERSION"));

    let local = jiff::ZonedDateTime::now();

    // Equivalent of `date -R` on linux, e.g. "Sun, 24 Dec 2017 05:19:22 +0100".
    let date_r = format!("{}", local.strftime("%a, %d %b %Y %H:%M:%S %z"));
    println!(
        "{package} ({version}-1) {distribution}; urgency=low

  * New release

 -- Andrew Straw <strawman@astraw.com>  {date_r}"
    );
}

#[cfg(test)]
mod tests {
    use super::debian_upstream_version;

    #[test]
    fn only_first_stable_release_needs_an_extra_component() {
        assert_eq!(debian_upstream_version("1.0.0"), "1.0.0.0");
        assert_eq!(debian_upstream_version("1.0.1"), "1.0.1");
    }

    #[test]
    fn release_candidates_use_debian_tilde() {
        assert_eq!(debian_upstream_version("1.0.1-rc.1"), "1.0.1~rc.1");
    }
}
