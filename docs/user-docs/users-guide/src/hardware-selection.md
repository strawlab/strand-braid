# Hardware selection

## PC requirements

* Ubuntu Linux Long Term Support (LTS) releases and Debian 13 (Trixie) on
  amd64 are supported. The Windows (x86_64) and macOS (Apple Silicon) packages
  are experimental. See [Installation](./installation.md).
* Fast CPU. Currently an Intel CPU is recommended due to the use of the Intel
  Integrated Performance Primitives Library.
* Memory usage is not expected to be particularly high, because processing
  occurs in realtime.
* Sufficient and fast interfaces to cameras. If your cameras are USB3 or Gigabit
  ethernet, your computer needs to support enough bandwidth.
* Disk space and speed. For realtime tracking, the tracking data is only modest
  in size and so no particularly high performance requirements exist. With
  hardware-accelerated H.264 encoding (see below), compressed video can be saved
  to MP4 files with only modest CPU and disk requirements. For streaming
  uncompressed, raw video to disk (with MP4 or the FMF format), very fast disks
  and lots of disk space are required.

### Hardware-accelerated video encoding

Strand Camera can send frames to [FFmpeg](https://ffmpeg.org/) for H.264
encoding. FFmpeg also supports Intel Quick Sync and AMD AMF with suitable
drivers and builds. With a [supported NVIDIA GPU](https://developer.nvidia.com/video-encode-and-decode-gpu-support-matrix-new),
choose **ffmpeg -c:v h264_nvenc** under
**MP4 Codec** to leave more CPU time for tracking. Install the NVIDIA driver
and an FFmpeg build with `h264_nvenc` on the camera computer. Make sure
`ffmpeg` is on its `PATH`.

At startup Strand Camera tries to encode one camera frame with FFmpeg's
`h264_nvenc` and discards the output. If this succeeds, the browser offers
that encoder and selects it by default. If FFmpeg is present but the test
fails, Strand Camera selects the software encoder `libx264`. Check CPU load
and recording speed before an experiment. A single frame does not establish
that the encoder can keep up with the camera.

For live recording from Python, see
[recording with FFmpeg](scripting-with-python.md#demo-recording-a-color-video-with-the-ffmpeg-codec).

#### Converting existing recordings

`strand-convert` is a command-line tool that converts saved recordings or
TIFF image stacks to MP4. It chooses how to encode the video independently
of Strand Camera's live recording settings.

If you omit `--encoder`, the choice depends on the input.

* For MP4 or MKV containing H.264, it copies the video stream without
  re-encoding.
* For uncompressed MKV, FMF or a TIFF stack, it uses `less-avc`. This
  preserves Mono8 pixel values exactly. For RGB8, the default subsamples
  color. Use `--encoder less-avc-lossless-rgb` for lossless RGB8.

This command uses FFmpeg to compress an FMF recording on an NVIDIA GPU.

```sh
strand-convert -i movie.fmf -o movie.mp4 --encoder ffmpeg --ffmpeg-codec h264_nvenc
```

With `--encoder ffmpeg` alone, the tool uses the CPU encoder `libx264`.
Both FFmpeg choices above use lossy compression by default.

#### Migrating from direct NVENC

Direct NVENC is deprecated. If an existing `strand-convert` command or
script specifies `--encoder nv-enc`, replace that option with
`--encoder ffmpeg --ffmpeg-codec h264_nvenc`.

For live recording, **H264 NVENC (direct, deprecated)** uses NVIDIA's
library in the camera process. It remains available when its own test
succeeds and is still the default on those systems if FFmpeg is missing.
The direct encoder's CUDA device and bitrate controls do not configure FFmpeg.

## Camera requirements

Basler cameras using the Pylon API and Allied Vision cameras using the Vimba X
API are supported. In addition, consumer webcams (UVC and similar) are
supported as a development convenience (see [Webcams](#webcams) below).

### Basler cameras

Due to the use of the Pylon API, any camera which can be used in the Pylon
Viewer can be used in principle. In practice, we regularly test with the
following cameras:

* Basler a2A1920-160umPRO
* Basler a2A1920-160umBAS
* Basler acA1300-200um
* Basler acA640-120gm

### Allied Vision cameras

Due to the use of the Vimba X API, any camera which can be used in the Vimba
Viewer can be used in principle. In practice, we have tested with the following
cameras:

* Allied Vision Alvium 1800 U-240m

### Webcams

Consumer webcams (UVC and similar) are supported through the `webcam` camera
backend, which uses the operating system's native capture interface (V4L2 on
Linux, AVFoundation on macOS, and Media Foundation on Windows). This backend is
intended as a **development convenience**, so that Strand Camera can run without
high-end machine-vision hardware.

Webcams expose almost none of the controls that machine-vision cameras do.
Hardware triggering, exposure time, gain, frame-rate limiting, and the generic
GenICam feature accessors are **not** available; only device selection, frame
capture, and a choice between `RGB8` (default) and `Mono8` pixel formats are
supported. Because hardware triggering is unavailable, webcams are not suitable
for synchronized multi-camera 3D tracking with Braid.

Select the webcam backend explicitly (Pylon remains the default):

```sh
strand-cam --camera-backend webcam
```

A specific webcam can be chosen by its human-readable name (as printed at
startup) or by its index. If `--camera-name` is omitted, the first enumerated
webcam is used:

```sh
strand-cam --camera-backend webcam --camera-name "Integrated Camera"
strand-cam --camera-backend webcam --camera-name 0
```
