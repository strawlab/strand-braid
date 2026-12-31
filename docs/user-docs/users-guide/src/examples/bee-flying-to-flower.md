# Quick start with a bee flight

[All examples](gallery.md) / `20250630_174010_original.braidz`

Watch six seconds of flight in an indoor tunnel, replayed at half speed.
You can explore the 3D flight path in your browser without installing
anything. To make the video yourself, you’ll also need Strand-Braid.

## Watch the flight

<video class="example-player" width="1600" height="1004" controls muted loop playsinline preload="metadata" poster="https://strawlab-cdn.com/assets/braid-examples/bee-flying-to-flower/v1/poster.jpg" src="https://strawlab-cdn.com/assets/braid-examples/bee-flying-to-flower/v1/bee-flying-to-flower.mp4" aria-label="A simple example of a bee flying to a flower in an indoor tunnel"></video>

Camera images at 20 fps · 0.5× replay · Tracking at 40 Hz.
Rings show the 3D estimates projected into the camera images. On the right,
lines connect each estimate to the cameras that contributed to it.

[Watch the MP4 directly](https://strawlab-cdn.com/assets/braid-examples/bee-flying-to-flower/v1/bee-flying-to-flower.mp4).
The same flight appears in Fig. 8e,f of
[Harrap and Straw (2026)](https://doi.org/10.21769/BioProtoc.5901).

## Explore the trajectory in your browser

1. Download and extract the [example ZIP (20.6 MB)](https://strawlab-cdn.com/assets/braid-examples/bee-flying-to-flower/v1/20250630_174010_bee-flying-to-flower-example-v1.zip).
2. Open the [BRAIDZ viewer](https://braidz.strawlab.org/), choose
   **Select a BRAIDZ file** and open `20250630_174010_original.braidz`
   from the extracted folder. The file stays on your computer.
3. Check **Archive Summary** for five cameras and one 3D trajectory.
   Under **3D Trajectories**, switch between **Top-view (XY)** and **Side-view (XZ)**.
   Compare the path from above with its height in the side view.

The viewer shows the full recording, frames 20119–20594. The video
shows frames 20143–20383, with one 3D position estimate at each of
241 tracking time steps.

## Render the video locally

[Install Strand-Braid](../installation.md) 1.0.0 or later. Open a terminal
in the extracted folder containing `bee-flying-to-flower.toml` and run the following command.

```sh
braid-process-video config-toml --config-toml bee-flying-to-flower.toml
```

Look for `bee-flying-to-flower.mp4` in the same folder. It should play for
about 12 seconds and show two camera views alongside the 3D reconstruction.
The renderer uses the saved calibration and position estimates. To calculate
new estimates from the detections, see [Offline retracking](../braid_offline_retracking.md).

## Camera views and calibration

The gold numbers in the 3D view identify the cameras listed in the two
`[[input_video]]` entries. The other three cameras can also contribute
to the reconstruction. The ZIP contains recordings from all five.

```toml
[output.video_options]
columns = 1
hold_last_frame = true
time_dilation_factor = 2.0
```

The two views appear in a single column. At half speed, the six-second
flight takes twelve seconds to replay. Each image and its ring remain visible until the next
camera image arrives. The 3D view updates on every tracking frame.

```toml
[output.video_options.arena]
stl = "tunnelonlywithflower.stl"
trail_frames = 120
show_cameras = true
show_rays_to_3d_object = true
```

The STL file describes the tunnel and flower. The calibration in the
BRAIDZ archive determines the positions and fields of view of the cameras.
With `show_rays_to_3d_object = false`, the camera outlines and the flight
path remain visible, but the lines connecting them disappear.

<details>
<summary>Complete TOML configuration</summary>

```toml
{{#include bee-flying-to-flower.toml}}
```

</details>

[Processing saved videos](../processing-saved-videos.md) describes the rendering options.

[Manifest](bee-flying-to-flower/v1/manifest.json) ·
[SHA-256 checksums](bee-flying-to-flower/v1/downloads.sha256)

{{#include credit.md}}
