# Changes since the protocol paper

[Harrap and Straw (2026)](https://doi.org/10.21769/BioProtoc.5901) published
*Low-Latency Multicamera 3D Tracking of Insects With Braid*
in *Bio-protocol* 16(24), e5901. The paper and its
[data and downloads](https://doi.org/10.5281/zenodo.24309102) describe
Strand-Braid **1.0.0-rc.6**. This page explains how to follow the protocol
with **1.0.0**. It also corrects the Rerun version and launch instructions
for readers using the [original rc.6 release](https://github.com/strawlab/strand-braid/releases/tag/1.0.0-rc.6).

## Summary

| Step | What is different |
| :--- | :--- |
| C1–C3 | File names carry the new version number. |
| B5, I6, L3, M3 | Use Rerun 0.45 with Strand-Braid 1.0.0 or Rerun 0.33 with 1.0.0-rc.6. |
| F3b, Troubleshooting 3 | Strand Camera checks the PTP clock at startup. With `ptpd`, as in the paper, there is nothing to change. |
| F3d | The terminal shows no QR code. Use the `Predicted URL:` line in the log or `http://127.0.0.1:1234/`. |
| K9, K10, O2 | A file has a temporary `.partial` name while it is written. |
| L3a | Correction to the paper, for all versions: set `RERUN_VIEWER_URL` *before* launching Braid. |

The protocol's downloads (`config.TOML`, `retrack_paras.toml`, the Basler
`.pfs` file and the AprilTag coordinates) work unchanged with 1.0.0,
and so do the line numbers which the paper gives for `config.TOML`.

## Step by step

### C. Install Strand-Braid

For Strand-Braid 1.0.0 on Ubuntu 24.04, look for
`strand-braid-ubuntu-2404-1.0.0.zip` on the
[releases page](https://github.com/strawlab/strand-braid/releases).
For step C3, run this command from the extracted directory.

```sh
sudo apt install ./strand-braid_1.0.0-1_amd64.deb
```

The **Downloads** table at the top of the release notes lists the packages.
Beside each `.zip` is a checksum file, with which the download can be checked
(see [Installation](./installation.md#checking-a-download)). There is now also
a package for Debian 13 (Trixie), and experimental portable packages for
Windows and macOS. The protocol was written and tested on Ubuntu 24.04 only.

### B5, I6, L3, M3. Rerun

The `.rrd` files written by Strand-Braid (`braid-april-cal-cli --rerun-save`
in step I4, `braidz-export-rrd` in step M3) and the live stream of step L3
must be opened with a Rerun viewer of a compatible version. Strand-Braid is
built with one version of Rerun:

| Strand-Braid | Rerun |
| :--- | :--- |
| 1.0.0-rc.6 | 0.33 |
| 1.0.0 | 0.45 |

The paper names Rerun 0.22.1. In step B5, use the table above to select
the matching version. For Strand-Braid 1.0.0, run the following command.

```sh
pip install "rerun-sdk==0.45.*"
```

The programs which write `.rrd` files log the Rerun version they are built
with. Double-clicking a `.braidz` file (step M2) opens the viewer built into
Strand-Braid, `rerun-braidz-viewer`, which is always the right version.

### F1. The Braid configuration file

The protocol's `config.TOML` is read as before. Two differences may be
noticed:

- `[trigger]` has a new setting, `utc_offset_secs`. It is not in the
  protocol's file, and its default, 0, is the right value for `ptpd`. See
  F3b below.
- `braid-show-config` prints the settings in the order in which they are
  defined, rather than alphabetically, and prints numbers as they were set
  (`alpha = 0.01` rather than `alpha = 0.009999999776482582`).

Every object detection parameter (`[cameras.point_detection_config]`) now has
a default. A configuration need only list the parameters it changes. The
protocol's file, which lists them all, is still valid.

### F3b and Troubleshooting problem 3. Camera synchronization

Braid converts the cameras' PTP time to UTC. With `ptpd`, as in the protocol,
PTP time already is UTC. Strand Camera 1.0.0 checks this for each camera
at startup.

- After the cameras are powered on, a camera can follow its own clock for some
  seconds until it synchronizes to `ptpd`. Strand Camera then logs "waiting 1
  second in case the camera has not yet synchronized to the grandmaster" and
  waits up to 60 seconds. The "Is time running backwards?" warnings which the
  paper describes for the first launch can still appear briefly.
- If the cameras do not synchronize within that time, Strand Camera stops with
  an error beginning "PTP time is N seconds ahead of this computer's clock",
  which says what to do. If it says the grandmaster "sends neither UTC nor
  TAI", `ptpd` is not working: see Troubleshooting problem 3 of the paper
  (repeat step B4). Such a setup previously gave a continuous stream of "Is
  time running backwards?" warnings.
- A hardware PTP grandmaster, unlike `ptpd`, sends the PTP timescale (TAI),
  37 seconds ahead of UTC. Set `utc_offset_secs = 37` in `[trigger]` for one.
  Strand Camera names this setting when it finds such a grandmaster.

See [PtpSync](./braid_configuration_and_launching.md#ptpsync--gige-cameras-synchronized-over-the-network-with-ptp)
and [Troubleshooting](./troubleshooting.md).

### F3d. Opening the Braid browser interface

Braid no longer prints a QR code in the terminal (Video 3 shows the old
output). Instead:

- Look in the Braid log for the lines beginning `Predicted URL:`, and copy an
  address into the browser. An address with an access token is followed by the
  time until which the token is valid (30 minutes). A browser which has opened
  the interface once stays logged in.
- On the computer running Braid, `http://127.0.0.1:1234/` also works, with the
  port `1234` from `http_api_server_addr` in the protocol's `config.TOML`. It
  needs no token, so it can be bookmarked.
- To open the interface on a phone or another computer, click **Connect a
  device 📱** in the interface. It shows a QR code for each address.

See [Opening the Braid browser interface](./braid_configuration_and_launching.md#opening-the-braid-browser-interface).

### H. Intrinsic calibration

Unchanged. The calibration file is saved to `~/.config/strand-cam/camera_info`
as before, with the mean reprojection distance on line 2 (step H5b). Text
values in the file are now quoted with double instead of single quotes, which
makes no difference to reading it.

### I. Extrinsic calibration

Unchanged when intrinsic calibrations are given, as in step I4. The summary
has the same sections as described in step I5.

Without intrinsic calibrations (no `--intrinsics-yaml-dir`), which the
protocol does not use, `braid-april-cal-cli` now fits each camera with zero
skew and square pixels, giving lower reprojection errors. It refuses AprilTags
which all lie in one plane, which cannot calibrate a camera without known
intrinsics, with an error that says so.

### K9, K10. Recording

While a file is being written, it has `.partial` added to its name. An MP4
recording is `<name>.mp4.partial` until the recording is stopped, and then
gets its final name, as described in step K9. A `.braidz` file is likewise
assembled under a `.partial` name and renamed when complete. If recording is
interrupted (e.g. Braid is killed), what was recorded stays under the
`.partial` name. A file without `.partial` is always complete.

### L3a. Live view in Rerun: correction to the paper

The paper says to set `RERUN_VIEWER_URL` "before tracking a focal bee (before
step K5)". Braid reads it only when it starts, so it must be set in the
terminal in which Braid is then launched (step K2):

```ignore
export RERUN_VIEWER_URL="rerun+http://127.0.0.1:9876/proxy"
braid run <config.toml>
```

Start Rerun (step L3b) before or after, in another terminal. This applies to
every version, including 1.0.0-rc.6.

### O. Re-tracking

`braid-offline-retrack` is used as in steps O2 and O4. It now writes no
`.braidz` file at all when it fails, rather than a truncated one, and removes
the `.braid` directory in which it was assembling its output (keep it with
`--keep-braid-dir-on-fail`). It refuses to start if that directory already
exists, e.g. from another run to the same output.

### Data analysis

The data in `.braidz` files, including `kalman_estimates.csv.gz`, have the
same columns as before, so the protocol's notebooks work unchanged. Additions
and small differences:

- `braid_metadata.yml` has new entries: `original_recording_time_zone` (the
  name of the time zone of the recording, e.g. `Europe/Berlin`),
  `saving_time` (when the file was written) and `ptp_utc_offset_secs`.
- Times written as text have no trailing zeros in their fractional seconds
  (`17:41:58.5+01:00` rather than `17:41:58.500+01:00`). Both are valid
  RFC 3339.
- The `pybraidz-chunked-iter` Python package requires Python 3.10 or newer.
  The protocol uses Python 3.13.

## What else is new

The headline changes of each release are at the top of its section in
[`CHANGELOG.md`](https://github.com/strawlab/strand-braid/blob/main/CHANGELOG.md).
Changes in 1.0.0 include

- time zone names saved with recordings, and times of day shown in them by
  `braidz-cli`
- concave `valid_region` polygons masked as drawn
- `strand-convert --encoder ffmpeg`, and lossless RGB in MP4 files
- `strand-cam --list-cameras --json`, which prints the connected cameras as
  JSON (`--list-cameras` alone, which already existed in 1.0.0-rc.6, lists
  the system camera names of all connected cameras and is a quicker
  alternative to steps D3 and E1)
