# A bee approaching a flower twice in an indoor tunnel

[All examples](gallery.md) / `20250630_142704_original.braidz`

This 19-second segment includes two approaches to the flower. About eight
seconds into the replay, the bee turns and flies back down the tunnel.

<video class="example-player" width="1600" height="502" controls muted loop playsinline preload="metadata" poster="https://strawlab-cdn.com/assets/braid-examples/bee-second-approach-to-flower/v1/poster.jpg" src="https://strawlab-cdn.com/assets/braid-examples/bee-second-approach-to-flower/v1/bee-second-approach-to-flower.mp4" aria-label="A bee approaching a flower twice in an indoor tunnel"></video>

Camera images at 20 fps · 1× replay · Tracking at 40 Hz.
Rings show the 3D estimates projected into the camera images. On the right,
lines connect each estimate to the cameras that contributed to it.

**[Example ZIP (39.1 MB)](https://strawlab-cdn.com/assets/braid-examples/bee-second-approach-to-flower/v1/20250630_142704_bee-second-approach-to-flower-example-v1.zip)**
· <a href="https://strawlab-cdn.com/assets/braid-examples/bee-second-approach-to-flower/v1/bee-second-approach-to-flower.mp4">MP4</a>

Frames 19030–19790 · 761 tracking time steps at 40 Hz, with one 3D estimate per step.

Shows part of the flight plotted in Fig. 7 and shown in Video 5 of
[Harrap and Straw (2026)](https://doi.org/10.21769/BioProtoc.5901).

## Video rendering

The example ZIP contains the configuration and all input files. The
following command runs in the extracted directory with
[Strand-Braid](../installation.md) 1.0.0 or later installed.

```sh
braid-process-video config-toml --config-toml bee-second-approach-to-flower.toml
```

The renderer writes `bee-second-approach-to-flower.mp4` using the archived 3D estimates.

## Flight interval and trail length

The replay covers seconds 52 through 71 of the recording.

```toml
skip_n_first_output_frames = 2080
max_num_frames = 2841
```

Both frame indices count from the start of the synchronized input.
At 40 Hz, frame index 2080 corresponds to 52 seconds. The upper limit
is exclusive, so the last frame has index 2840. The interval contains
761 position estimates.

```toml
[output.video_options.arena]
trail_frames = 120
```

At 40 Hz, a trail of 120 frames shows the previous three seconds of flight.
A value of 40 shortens the trail to one second.

<details>
<summary>Complete TOML configuration</summary>

```toml
{{#include bee-second-approach-to-flower.toml}}
```

</details>

[Processing saved videos](../processing-saved-videos.md) describes the rendering options.

[Manifest](bee-second-approach-to-flower/v1/manifest.json) ·
[SHA-256 checksums](bee-second-approach-to-flower/v1/downloads.sha256)

{{#include credit.md}}
