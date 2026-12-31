# Following the Braid protocol with 1.0.0

Harrap MJM, Straw AD. Low-Latency Multicamera 3D Tracking of Insects With Braid.
Bio-protocol 16(24), e5901 [doi:10.21769/BioProtoc.5901](https://doi.org/10.21769/BioProtoc.5901)

The paper and its [downloads](https://doi.org/10.5281/zenodo.24309102) use
[Strand-Braid 1.0.0-rc.6](https://github.com/strawlab/strand-braid/releases/tag/1.0.0-rc.6).
Use the paper’s step numbers below to adapt the procedure for **1.0.0**.
Two corrections also apply to rc.6. Use Rerun 0.33 with that release and
set `RERUN_VIEWER_URL` before starting Braid for live visualization.

## Changes by protocol step

| Step | What to do with 1.0.0 |
| :--- | :--- |
| B2 | Install pylon 26.11.2 for the bundled Basler camera library. |
| B5, I6, L3, M3 | Use Rerun 0.45 for calibration, live viewing and exported recordings. |
| C1–C3 | Use the 1.0.0 package names below. |
| F1, F3b, Troubleshooting 3 | Keep the default UTC offset for `ptpd`. Strand Camera now checks synchronization at startup. |
| F3d | Open a `Predicted URL:` from the log. The terminal no longer shows a QR code. |
| K2, L3a | For live viewing, set `RERUN_VIEWER_URL` in the terminal before launching Braid in K2. |
| K9, K10 | Wait for the final filename before opening a recording. Check the log if a file retains its `.partial` suffix. |
| O2, O4 | Check for an existing output directory before retracking. See the failure handling below. |

The protocol’s `config.TOML`, `retrack_paras.toml` and AprilTag coordinates
use the same formats in 1.0.0. The line numbers in the paper refer to the
downloaded `config.TOML`.

## Step by step

### B2. Basler camera software

In B2a–d, replace the paper’s pylon 7.3.0 installer with the **26.11.2**
Linux x86-64 Debian installer from Basler. Follow its installation
instructions. The command in B2c names packages from the old installer.
Then check each camera in pylon Viewer as in B2e–h and close the viewer.

If you set `PYLON_CABI` for rc.6, run `unset PYLON_CABI` in the terminal
where you will launch Braid to use the bundled library. For other runtime
versions, see [matching the library to pylon](./installation.md#selecting-or-upgrading-the-pylon-version-basler-cameras).

Check the Basler `.pfs` file used in F1d. With pylon 26, enabling chunk mode
can leave GigE images without timestamps. If Strand Camera reports missing
timestamps, set `ChunkModeActive` to `0` in that file and restart Braid.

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

### D3 and E1. Identifying cameras

As in rc.6, `strand-cam --list-cameras` lists the system camera names.
In 1.0.0, add `--json` to read the list from a script.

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
`.partial` name. The rename marks the end of writing.
It does not establish that every expected frame was captured.

When recording from Braid, wait for synchronization before starting.
New MP4 files identify the timestamp clock in `timestamp_source`.
If the clock changes during a recording, Strand Camera stops recording
and logs an error. See [matching video frames to tracking data](./processing-saved-videos.md#matching-video-frames-to-tracking-data).

### K2 and L3a. Starting live visualization

The paper says to set `RERUN_VIEWER_URL` "before tracking a focal bee (before
step K5)". Braid reads it only when it starts, so it must be set in the
terminal in which Braid is then launched (step K2).

```sh
export RERUN_VIEWER_URL="rerun+http://127.0.0.1:9876/proxy"
braid run config.TOML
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

## Other changes

For release highlights and the full list of changes, see the
[changelog](https://github.com/strawlab/strand-braid/blob/main/CHANGELOG.md).
