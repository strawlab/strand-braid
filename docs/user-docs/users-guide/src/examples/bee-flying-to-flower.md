# A simple example of a bee flying to a flower in an indoor tunnel

[All examples](gallery.md) / `20250630_174010_original.braidz`

The two camera views show the same six seconds of flight. The 3D view
shows the bee’s path relative to the flower and all five cameras.

<video class="example-player" width="1600" height="1004" controls muted loop playsinline preload="metadata" poster="https://strawlab-cdn.com/assets/braid-examples/bee-flying-to-flower/v1/poster.jpg" src="https://strawlab-cdn.com/assets/braid-examples/bee-flying-to-flower/v1/bee-flying-to-flower.mp4" aria-label="A simple example of a bee flying to a flower in an indoor tunnel"></video>

Camera images at 20 fps · 0.5× replay · Tracking at 40 Hz.
Rings show the 3D estimates projected into the camera images. On the right,
lines connect each estimate to the cameras that contributed to it.

**[Example ZIP (20.6 MB)](https://strawlab-cdn.com/assets/braid-examples/bee-flying-to-flower/v1/20250630_174010_bee-flying-to-flower-example-v1.zip)**
· <a href="https://strawlab-cdn.com/assets/braid-examples/bee-flying-to-flower/v1/bee-flying-to-flower.mp4">MP4</a>

Frames 20143–20383 · 241 tracking time steps at 40 Hz, with one 3D estimate per step.

Shows data also plotted in Fig. 8e,f of
[Harrap and Straw (2026)](https://doi.org/10.21769/BioProtoc.5901).

## Video rendering

The example ZIP contains the configuration and all input files. The
following command runs in the extracted directory with [Braid installed](../installation.md).

```sh
braid-process-video config-toml --config-toml bee-flying-to-flower.toml
```

The renderer writes `bee-flying-to-flower.mp4` using the archived 3D estimates.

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
