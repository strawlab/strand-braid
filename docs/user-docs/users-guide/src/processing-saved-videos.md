# Processing recorded videos using Braid

## Overview

`braid-process-video` combines recordings from one or more cameras into a
single MP4. It uses the timestamps embedded in the recordings to align
the camera views, even when the cameras saved different numbers of images.
The original recordings remain unchanged.

A BRAIDZ archive from the same experiment adds tracking information.
The renderer can mark 2D detections in each image, project the estimated
3D positions back into the camera views, or show the trajectories
alongside a model of the arena. These overlays use the saved tracking
results. [Offline retracking](braid_offline_retracking.md) describes how
to recompute the trajectories.

The input videos must be saved by Braid or Strand Camera, which store a
timestamp with every frame.

![Camera recordings, an optional TOML configuration and an optional BRAIDZ archive produce a composite MP4.](images/braid-process-video.png)

By default, rendering an MP4 requires `ffmpeg` on your `PATH` with an H.264
encoder. You can also [choose a built-in encoder](#choosing-an-encoder).

## Automatic configuration

For a directory containing camera movies recorded by Braid and at most
one BRAIDZ archive, the following command generates a default configuration
and renders the video.

```sh
braid-process-video auto-config --input-dir /path/to/experiment
```

The output is `/path/to/experiment-rendered.mp4`. Before rendering,
`auto-config` prints the TOML configuration it will use in the terminal
log. The text between the lines of three backticks can be saved as
`experiment.toml` and edited for subsequent runs. Absolute input paths
remain valid if the configuration file moves.

## Custom configuration

This configuration combines two camera views and overlays the 2D detections
from the corresponding BRAIDZ archive. Relative paths refer to the
directory containing the TOML file.

```toml
input_braidz = "20211011_163203.braidz"

[[input_video]]
filename = "movie20211011_163224.mp4"

[[input_video]]
filename = "movie20211011_163228.mp4"

[[output]]
type = "video"
filename = "composite.mp4"
```

With this configuration saved as `experiment.toml`, the following command
writes `composite.mp4`.

```sh
braid-process-video config-toml --config-toml experiment.toml
```

## Examples

The [Braid examples](examples/gallery.md) show three honey bee flights from
[Harrap and Straw (2026)](https://doi.org/10.21769/BioProtoc.5901). Each
example page has the complete TOML file used to render its video and a ZIP
with the tracking archive, the camera recordings and the tunnel model.

| Recording | Rendering settings |
| --- | --- |
| [A bee flying to a flower](examples/bee-flying-to-flower.md) | Two camera views and the positions of all five cameras |
| [A bee approaching a flower twice](examples/bee-second-approach-to-flower.md) | A 19-second interval with a three-second trail |
| [Three bees](examples/three-bees-in-tunnel.md) | Separate colors for tracks 1, 3 and 8 |

The same input files are in the
[source dataset on Zenodo](https://doi.org/10.5281/zenodo.18480289).

- `braid_tracking_data.zip` contains the BRAIDZ and camera files under
  `braid_tracking_data/bee_tracking/` in `bee_tracking_data/1740/`,
  `bee_tracking_data/1427/` and `multibee_tracking_data/1720/`.
- `protocol_downloads.zip` contains
  `custom_equipment_cad_files/Insect_flight_arena_with_frame/tunnelonlywithflower.stl`
  under its top-level folder.

The frame timestamps in these camera recordings are Braid time. The camera
receive times in the BRAIDZ archives are about 24 ms later, almost one 25 ms
tracking interval, so matching these recordings to receive times would assign
each image to the preceding tracking frame. The next section describes how
this is avoided.

## Matching video frames to tracking data

When a BRAIDZ archive accompanies the videos, each video frame is assigned to
a tracking frame by comparing the timestamp saved with the video frame to the
timestamps in `data2d_distorted.csv.gz` in the archive. For every camera and
frame, the archive holds timestamps from two clocks. `timestamp` is Braid
time, computed by Braid's synchronization. `cam_received_timestamp` is the
time at which the camera host received the image, which is later by the
acquisition latency. Strand Camera saves Braid time with the video frames when
it is available and the receive time otherwise. Comparing video timestamps
from one clock with BRAIDZ timestamps from the other can assign an image to
the wrong tracking frame. Through 1.0.0-rc.6, `braid-process-video` always used
receive times. Version 1.0.0 can select the clock automatically.

All videos must use the same clock. With the default global setting
`timestamp_clock = "automatic"`, the clock of each video is determined as
follows.

- Recordings made by newer versions of Strand Camera name the clock in their
  H.264 metadata, and this is used.
- For any other input, every frame timestamp is compared with the nearest
  value in each of the two BRAIDZ columns for that camera. The video
  is on the clock that is within 10 µs for every frame, and it must have at
  least two frames. If this is true for both clocks, the one which is
  consistently closer is used. If they are equally close and select the same
  tracking frames, the choice makes no difference and receive time is used.
  Otherwise, `braid-process-video` stops with an error rather than
  guess. This applies to older MP4 recordings and to FMF and Strand Camera
  MKV files. Which clock such a file carries depends on the version of Strand
  Camera that saved it. For example, version 0.11 saved receive times in MKV
  files. Only the timestamps embedded in an H.264 stream are indexed when the
  file is opened. For other inputs, the comparison reads through the file
  once more.

`braid-process-video` logs the clock of each video and what it is based on.

For a recording whose clock is known, the clock can be set before the first
TOML table.

| Setting | Column in `data2d_distorted.csv.gz` |
| --- | --- |
| `timestamp_clock = "braid_time"` | `timestamp` |
| `timestamp_clock = "camera_host_receive_time"` | `cam_received_timestamp` |

An explicit setting bypasses the comparison. It is an error if it contradicts
the clock named in the H.264 metadata. The separate
`sync_threshold_microseconds` setting is the tolerance for matching individual
frames once the clock is known. It defaults to half of the frame interval.

## Cameras mounted upside down

`rotate_180 = true` in an `[[input_video]]` section shows this camera turned by
180 degrees, together with the 2D detections and reprojected estimates drawn
over it. The setting affects only the appearance of video outputs. All
coordinates, including those of `crop`, remain in the pixels of the saved
images.

```toml
[[input_video]]
filename = "movie20211011_163224.mp4"
rotate_180 = true
```

## Selecting frames

`skip_n_first_output_frames` and `max_num_frames`, set before the first TOML
table, count from the start of the synchronized input. For example, 2080 and
2841 render the frames with indices 2080 through 2840.

## Video output options

### Choosing an encoder

When you omit `codec`, including in `auto-config`, `braid-process-video`
runs FFmpeg. By default it passes no `-c:v` option, so FFmpeg chooses its
default encoder for MP4. The timestamp rewrite requires H.264. If your
FFmpeg build chooses another format, select an H.264 encoder explicitly.

FFmpeg output uses 4:2:0 chroma subsampling. If the composite has an odd
width or height, the renderer adds one white column on the right or one
white row at the bottom to make both dimensions even.

For example, to use NVIDIA hardware encoding, add the following table to
the video output in your TOML file.

```toml
[output.video_options]
codec = "ffmpeg"
ffmpeg_codec = "h264_nvenc"
```

For CPU encoding with x264, use `ffmpeg_codec = "libx264"`. Check
`ffmpeg -encoders` for the encoders included in your build. If the selected
encoder fails, rendering stops with an error.

To render without FFmpeg, set `codec = "openh264"` or `codec = "lessavc"`
and omit `ffmpeg_codec`.

### Layout and timing

The following fields can be set under `[output.video_options]`.

- `time_dilation_factor` slows the output. A value of 2.0 doubles the playback
  duration.
- `hold_last_frame = true` keeps each camera's last available image together
  with its annotations and timestamp until another image arrives. This is
  useful when the cameras saved images at a lower rate than the tracking rate.
  It is off by default. A camera remains blank until its first image in the
  rendered interval. Holding never inserts observations into BRAIDZ output.
- `crop = [left, top, width, height]` uses source pixels and applies to every
  camera before scaling. The rectangle must fit each input.
- `columns` sets the maximum number of camera views per row. By default all
  cameras share one row.
- `output_width` sets the width of the output movie in pixels and must be an
  even number. The aspect ratio is preserved.
- `caption` adds a single line of text over the bottom of the movie.
- `object_ids` restricts the 3D estimates, and their reprojections into the
  camera views, to the listed IDs. Colors in `object_colors` use `#RRGGBB` and
  are assigned in the order of the ID list, or by ID modulo the number of
  colors when the list is omitted.
- `feature_style` and `feature_radius` style the 2D detections, and
  `reprojected_style` and `reprojected_radius` the reprojected 3D estimates.
  A style of `"display:none"` hides either.

### Arena view

The table `[output.video_options.arena]` adds a panel to the right of the
camera views. It shows the tracked 3D positions in a wireframe of an STL model
of the arena in an orthographic view.

- `stl` is the path of an ASCII or binary STL file, relative to the
  configuration file. The model must use the coordinate system of the camera
  calibration.
- `scale` gives metres per model unit (default 1.0) and `offset` a translation
  in metres applied after scaling (default zero).
- `trail_frames` is the number of preceding tracking frames shown as a trail
  behind each object (default zero). Trails break at gaps in tracking.
- `view_azimuth_degrees` and `view_elevation_degrees` set the view direction.
  With an azimuth of 0 the view looks along +Y with +X pointing right in the
  image, and positive values turn it counterclockwise as seen from +Z. The
  elevation is the angle by which the view looks down on the XY plane: 0 is a
  side view with +Z pointing up and 90 looks along -Z. The defaults, about
  198.3 and 24.1, were chosen for the flight tunnel of the
  [examples](examples/gallery.md).
- `scale_bar_length` is the length of the scale bar in metres (default 0.1).
- `legend` adds a single line of text near the bottom of the panel.
- `show_cameras = true` draws each calibrated camera with a frustum. Its
  corners are back-projected through the lens model onto a plane in front of
  the camera at the distance `camera_frustum_depth` in metres (default 0.15).
  Gold numbers identify the cameras whose videos are shown, in
  the order of the camera views. The remaining cameras are gray.
- `show_rays_to_3d_object = true` connects each 3D estimate to the centers of
  the cameras that contributed to it, as recorded for each object and tracking
  frame in the data association table of the BRAIDZ archive. These lines show
  which cameras contributed. They do not trace the measured pixel rays. A
  calibration with a refractive interface is refused.

The wireframe gives spatial context. Measurements of distances to surfaces
depend on how well the model is aligned with the camera calibration.
