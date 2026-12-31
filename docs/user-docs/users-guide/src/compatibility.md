# Compatibility in Strand-Braid 1.x

If you automate a documented workflow with Strand-Braid 1.0, you should be
able to upgrade within 1.x and keep using your scripts, configuration files
and recordings. This commitment covers Braid, Strand Camera and the
command-line tools documented in this guide on supported platforms.

## Scripts and configuration

We will keep documented command names, subcommands, options, configuration
keys and their meanings. We will preserve the distinction between successful
and failed commands, documented fields in machine-readable output and
documented scripting interfaces.

Minor releases may add options, configuration keys and output fields.
Scripts should select fields by name, tolerate extra fields and avoid
parsing log messages or terminal formatting. Browser layouts, internal
Rust APIs and features or platforms marked experimental may change
during 1.x.

## Recordings and reproducibility

We will keep reading BRAIDZ archives readable by 1.0.0, including older
recordings. We will preserve the meaning of recorded fields, their units
and the clocks to which timestamps refer. The
[BRAIDZ schema](https://github.com/strawlab/strand-braid/blob/main/braid/braid-types/braidz-schema-versioning.md)
has its own version. New recordings may contain additional files and
optional columns.

Tracking estimates can change when we fix a bug or improve an algorithm.
We will describe changes that can affect scientific results or recording
defaults in the [changelog](https://github.com/strawlab/strand-braid/blob/main/CHANGELOG.md).
For reproducibility, keep the exact software version, calibration, effective
settings and original data with your experiment. Record the versions of
external tools and camera drivers as well.

## Upgrading

Strand-Braid uses version numbers of the form `x.y.z`. The first number
(`x`) is the major version, the second (`y`) is the minor version and
the third (`z`) is the patch version.

Patch releases are for fixes. Minor releases can add features and deprecate
interfaces. We will document replacements when we deprecate an interface
and keep the old one working until at least 2.0.

If a security or data integrity problem requires an incompatible change
sooner, we will flag it in the release notes, identify affected workflows
and explain how to migrate. For example, a recording that previously
mixed timestamps from different clocks may have to stop with an error.
