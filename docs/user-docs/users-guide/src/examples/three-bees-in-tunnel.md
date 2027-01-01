# Tracking three bees together in an indoor tunnel

[All examples](gallery.md) / `20251015_172023_original.braidz`

The cyan and green tracks follow two bees flying towards the flower.
The pink track belongs to a third bee that stays near the entrance.

<video class="example-player" width="1600" height="502" controls muted loop playsinline preload="metadata" poster="https://strawlab-cdn.com/assets/braid-examples/three-bees-in-tunnel/v1/poster.jpg" src="https://strawlab-cdn.com/assets/braid-examples/three-bees-in-tunnel/v1/three-bees-in-tunnel.mp4" aria-label="Tracking three bees together in an indoor tunnel"></video>

Camera images at 16 fps · 0.33× replay · Tracking at 40 Hz.
Rings show the 3D estimates projected into the camera images. On the right,
lines connect each estimate to the cameras that contributed to it.

**[Example ZIP (20.9 MB)](https://strawlab-cdn.com/assets/braid-examples/three-bees-in-tunnel/v1/20251015_172023_three-bees-in-tunnel-example-v1.zip)**
· <a href="https://strawlab-cdn.com/assets/braid-examples/three-bees-in-tunnel/v1/three-bees-in-tunnel.mp4">MP4</a>

Frames 811–1016 · 206 tracking time steps at 40 Hz, with one 3D estimate per bee
per step.

Shows the recording used for the retracked trajectories in Fig. 9 of
[Harrap and Straw (2026)](https://doi.org/10.21769/BioProtoc.5901).

## Replay the Braid recording in Rerun

[Open the interactive example’s source and instructions](https://github.com/strawlab/strand-braid/tree/main/examples/python/braid_rerun_replay_three_bees).
Generate an RRD from the archived video and tracking results, then open it in [Rerun](../installation.md#installing-rerun).
Pause and drag to rotate the tunnel, or scrub the speed plot to see which
cameras contributed to each bee’s position.

The Rerun example circles measured detections associated with the three
tracks. The video above shows where the 3D estimates project into the
image. Compare the two when a bee passes out of a camera’s view.

Braid also has built-in Rerun support for [live tracking](../braid_3d_tracking.md#visualizing-live-tracking-with-rerun)
and [opening your own recordings](../braidz-files.md#visualizing-with-rerun).

## Video rendering

The example ZIP contains the configuration and all input files. The
following command runs in the extracted directory with
[Strand-Braid](../installation.md) 1.0.0 or later installed.

```sh
braid-process-video config-toml --config-toml three-bees-in-tunnel.toml
```

The renderer writes `three-bees-in-tunnel.mp4` using the archived 3D estimates.

## Track IDs and colors

The archive includes one camera movie from this multicamera experiment.
The replay spans 6.975 to 12.100 seconds of the recording. The example uses
`20251015_172023_original.braidz`, whose metadata lists
`braid-offline-retrack` as the saving program.

```toml
[output.video_options]
object_ids = [1, 3, 8]
object_colors = ["#4be5ed", "#ff90c6", "#c0ed65"]
```

The order of the two lists assigns cyan to track 1, pink to track 3 and
green to track 8. A single bee can receive a new track ID after a gap
in tracking. The correspondence between tracks and individual bees
therefore applies only to the selected interval.

```toml
[output.video_options.arena]
show_cameras = true
show_rays_to_3d_object = true
```

The lines show which cameras contributed to each position estimate.
The combination `object_ids = [8]` and `object_colors = ["#c0ed65"]`
displays only the green track.

Some estimated positions lie outside the tunnel model. They are shown as
estimated.

<details>
<summary>Complete TOML configuration</summary>

```toml
{{#include three-bees-in-tunnel.toml}}
```

</details>

[Processing saved videos](../processing-saved-videos.md) describes the rendering options.

[Manifest](three-bees-in-tunnel/v1/manifest.json) ·
[SHA-256 checksums](three-bees-in-tunnel/v1/downloads.sha256)

{{#include credit.md}}
