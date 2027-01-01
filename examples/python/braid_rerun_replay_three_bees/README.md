<!--[metadata]
title = "Replay a Braid recording in Rerun"
description = "Explore video and 3D tracks of three honey bees recorded with Braid. See which cameras contributed to each 3D estimate and compare their detections with flight speed."
tags = ["3D", "2D", "Object tracking", "Time series", "Blueprint"]
thumbnail = "https://strawlab-cdn.com/assets/braid-examples/three-bees-in-tunnel/v1/poster.jpg"
thumbnail_dimensions = [1600, 502]
channel = "main"
include_in_manifest = true
-->

# Replay a Braid recording in Rerun

Braid recorded the camera footage and tracked three honey bees in 3D. Rerun replays the results.
How many cameras can see a flying bee at once? Pause the replay, drag to
orbit the tunnel and count the rays ending at a bee. Scrub along the speed
plot and watch how the set of contributing cameras changes.

[Watch the same flight in the Braid User’s Guide](https://strawlab.github.io/strand-braid/examples/three-bees-in-tunnel.html).
The guide overlays **reprojected estimates**. This example circles **measured
detections** associated with the selected tracks, so the two can differ.

[Braid](https://strawlab.org/braid/) has built-in Rerun support for
[live 3D tracking](https://strawlab.github.io/strand-braid/braid_3d_tracking.html#visualizing-live-tracking-with-rerun),
[opening BRAIDZ files and exporting RRD recordings](https://strawlab.github.io/strand-braid/braidz-files.html#visualizing-with-rerun).
This standalone Python example reads the archived results directly.

## Run locally

From this directory, with [uv](https://docs.astral.sh/uv/), run

```sh
uv run --no-project --with . python -m braid_rerun_replay_three_bees
```

To generate a self-contained recording and open it with the standalone
Rerun 0.47 viewer, run

```sh
uv run --no-project --with . python -m braid_rerun_replay_three_bees --save three-bees.rrd
rerun three-bees.rrd
```

The example downloads the [20.9 MB input ZIP](https://strawlab-cdn.com/assets/braid-examples/three-bees-in-tunnel/v1/20251015_172023_three-bees-in-tunnel-example-v1.zip)
and verifies its SHA-256 checksum. Pass `--archive PATH.zip` to reuse a local
copy. The viewer needs only the resulting RRD.

## Reading the recording

- Frames 811–1016 contain 206 estimates each for tracks 1, 3 and 8. The
  positions and velocities come from the archived Kalman estimates. Speed
  is the magnitude of velocity in metres per second. Trails show up to
  120 samples. Positions outside the tunnel model are retained.
- Five calibrated camera centers come from the projection matrices.
  A ray represents a data association, not a measured line of sight.
  Three of the 618 estimates have no associated detections.
- The archive includes one movie from camera C1. Its 82 exposures in this
  interval are irregularly spaced. Embedded MISP timestamps must match
  the tracking clock to the nearest microsecond. The viewer holds each image
  and its rings until the next exposure while the 3D view updates at 40 Hz.
  Playback runs at one third speed.

## Data and attribution

Michael JM Harrap and Andrew D. Straw (2026),
[Low-Latency Multicamera 3D Tracking of Insects With Braid](https://doi.org/10.21769/BioProtoc.5901),
Fig. 9. [Archived data and CAD model](https://doi.org/10.5281/zenodo.18480289)
under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
The example selects a time interval and tracks, resizes and compresses the
camera images, adds overlays and extracts edges from the tunnel mesh.
