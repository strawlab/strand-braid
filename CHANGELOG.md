## 1.0.0 - 2027-01-02

### Highlights

* **Try Braid without cameras.** [Watch a bee approach a flower](docs/user-docs/users-guide/src/examples/bee-flying-to-flower.md),
  explore the 3D trajectory in your browser and recreate the video from
  five synchronized recordings.
* **Replay a Braid recording in Rerun.** [Follow three honey bees](examples/python/braid_rerun_replay_three_bees/README.md)
  through a flight tunnel in 3D and compare their speeds with detections
  in the synchronized camera footage.
* **See which cameras contributed to a 3D estimate.** `braid-process-video`
  can show the camera views alongside trajectories in a model of the arena.
  It checks which clock to use when matching video frames to tracking data.
* **Spot interrupted recordings.** MP4 and BRAIDZ files keep a `.partial`
  suffix while being written. Strand Camera identifies the timestamp clock
  in new MP4s and stops recording if that clock changes.
* **Record through FFmpeg.** Strand Camera now prefers FFmpeg for H.264
  recording. It tests NVIDIA encoding first and falls back to CPU encoding
  if that test fails. Direct NVENC is deprecated.

### Before upgrading

* `braid-process-video` now uses FFmpeg by default. If `ffmpeg_codec` is
  omitted, FFmpeg chooses the MP4 encoder, which must produce H.264.
  Set `ffmpeg_codec = "h264_nvenc"` to request NVIDIA encoding or
  `codec = "openh264"` to retain the previous built-in default. See
  [Choosing an encoder](docs/user-docs/users-guide/src/processing-saved-videos.md#choosing-an-encoder).
* [Install Rerun 0.47 separately](docs/user-docs/users-guide/src/installation.md#installing-rerun)
  for live visualization, `rerun-braidz-viewer` and opening new `.rrd` files.
  The included `rerun-importer-braidz` lets Rerun open `.braidz` files directly.
* The bundled Basler camera library requires pylon 26.11.2. For the other
  changes to the published procedure, see
  [Following the Braid protocol with 1.0.0](docs/user-docs/users-guide/src/protocol-paper-changes.md).
* Ubuntu LTS and Debian 13 are supported. The Windows x86-64 and Apple
  Silicon macOS packages are experimental.

### Recording and camera changes

* Direct NVENC encoding is deprecated. Strand Camera now selects FFmpeg's
  `h264_nvenc` when it can encode a test frame. With FFmpeg installed, a
  failed test selects `libx264`, which uses the CPU. Without FFmpeg, working
  direct NVENC remains the default. Existing direct selections still work.
  In `strand-convert`, use `--encoder ffmpeg --ffmpeg-codec h264_nvenc`.
* The Vimba backend now copies just the image from a payload with chunk
  data. It reports a frame error if the image is truncated or its location
  is ambiguous.
* `ads-apriltag` now accepts `machine-vision-formats` images such as
  `OImage<Mono8>` and `ImageRef<Mono8>` directly in `Detector::detect`.
  It validates the layout and borrows the pixels read-only. Detections
  borrow the detector to keep their tag families alive. The raw detector
  configuration is no longer exposed.
  Detector and family constructors, `Detector::add_family_bits`,
  `Detector::detect` and `Detection::family_type` now return `Result`.
  Replace `Detector::default()` with `Detector::new()?` in fallible code.
* NVENC buffer locks now require exclusive access in Rust. Locking an
  input buffer clears it, including padding. The wrapper checks the buffer
  length using the byte pitch and keeps encoder configuration pointers
  valid when parameters move.
* Reading a CUDA device name no longer risks freeing a buffer with the wrong
  size or leaking it when the driver returns an error.
* **Basler cameras need Pylon 26.11.2 instead of 7.3.** The packages contain a
  shim library built for this version. A shim that you downloaded for an older
  release of Strand Camera does not work any more: use one with `v2` in its
  name. If `PYLON_CABI` is set to an old one, change or remove it. On Windows,
  Pylon must be in the folder that its installer suggests, as the `PATH` is not
  searched for it any more.
* **Strand Camera says when Pylon is missing.** If the shim library for
  Basler cameras cannot be loaded, the error names the Pylon version to
  install and links to
  [Installing Pylon](docs/user-docs/users-guide/src/installation.md#installing-pylon-basler-cameras).
  The message used to suggest only that the shim library was missing. An
  error of a camera driver is also no longer printed twice.
* Fixed a panic when opening a Basler camera with Pylon 26.
* Strand Camera stops with an error if the images of a Basler GigE camera have no
  time stamp because the chunk mode of the camera is on. This happens with Pylon
  26. Set `ChunkModeActive` to 0 in the camera settings file.
* **MP4 files say which clock their frame timestamps are from.** Strand
  Camera saves Braid time when it is available and otherwise the time the
  host received the frame. The H.264 metadata of new recordings names the
  clock in `timestamp_source` (`BraidTime` or `CameraHostReceiveTime`).
  Older recordings do not have this field. A recording is now stopped, with
  an error in the log, if the clock changes while it is running. Previously
  such a file silently contained timestamps from both clocks. Braid
  synchronizes its cameras once, at startup, and its browser page offers
  recording only afterwards, so this can only affect a recording started
  before that from the camera's own Strand Camera page. The MP4 file is
  created when its first frame is saved rather than when recording is
  started.
* **`braid-process-video` matches video frames to tracking data on the
  right clock.** Video frames were always matched to the camera receive times
  in the BRAIDZ archive, although MP4 files saved while Braid was
  synchronized carry Braid time. With an acquisition latency near the frame
  interval, this could show an image with the tracking data of a neighboring
  frame. The clock is now read from the H.264 metadata. For recordings
  without it, the frame timestamps must agree exactly with one of the two
  clocks in the BRAIDZ archive, and otherwise processing stops with an error.
  The new `timestamp_clock` setting gives the clock explicitly. See
  "Matching video frames to tracking data" in the User's Guide.
* Problems when synchronizing videos with a BRAIDZ archive in
  `braid-process-video` (a camera or its 2D data missing from the archive, or
  no frame matching the start of the video) are reported as errors instead
  of panics.
* `braid-process-video` has new, optional video output settings: an arena
  panel showing the 3D tracks in the wireframe of an STL model (with the
  calibrated cameras and which of them contributed to each estimate), a
  selection of object IDs with a color per ID, cropping, a grid of camera
  views, an output width, a caption, and holding each camera image with its
  overlays until the next image arrives. They are described in the User's
  Guide.
* `braid-process-video` can show a camera turned by 180 degrees, together with
  its overlays, for cameras mounted upside down. Set `rotate_180 = true` in its
  `[[input_video]]` section.
* `braid-process-video` starts reading MKV files shortly before the time at
  which all videos have images. It used to decode them from the beginning,
  which took very long if one of the videos starts late in a long recording.
  The output is the same.
* `braid-process-video` recognizes the clock of long videos. It stopped with
  "Inconsistent clock evidence" if a single frame time was by chance closer to
  a time of the other clock.
* `braid-process-video` no longer stops with "in video is missing from BRAIDZ"
  if the first images of two videos were received at nearly the same time but
  belong to different frames.
* Fixed skipping frames in MKV files, for example with `strand-convert --skip`.
  If the second frame after the skipped ones was a keyframe, the first one was
  decoded without the frames it depends on.
* The User's Guide has a chapter of examples: three honey bee flights from
  the Braid protocol paper, each with its rendered video, the
  `braid-process-video` configuration that produced it and the downloadable
  data.
* Fixed `braid-process-video` slow motion. A `time_dilation_factor` of 2.0
  now doubles the duration. Previously it tripled it.
* `braid-process-video` uses the default codec when `[output.video_options]`
  is given without `codec`, instead of refusing the configuration.
* `fmf`, `ci2`, `freemovr-calibration` and `flytrax-apriltags-calibration`
  show their log messages again. They had shown none, whatever `RUST_LOG` was
  set to.
* Braid and Strand Camera no longer read a `.env` file. Set environment
  variables, such as `RUST_LOG` or `PYLON_CABI`, in the environment itself.
* A Strand Camera started by `braid run` logs what a Strand Camera started
  by hand logs, unless `RUST_LOG` is set. It used to log what Braid logs.
* The simulated camera backend, which is used for testing, takes its scenario
  from the new `--sim-scenario` argument of Strand Camera, or from
  `sim_scenario_filename` in the camera's section of a Braid configuration,
  instead of from the `STRAND_CAM_SIM_SPEC` environment variable.
* `show-timestamps --timestamp-source misp-microsectime` says when a file
  contains no MISP timestamps. For MKV files the error was "not (yet)
  implemented", and for FMF files and TIFF stacks the option was ignored and
  other timestamps were shown. Any other timestamp source which FMF files and
  TIFF stacks do not have is now also refused.
* `show-timestamps --progress` works with MKV files. It had failed with
  "unsupported option".
* Saving an MP4 file with the NVIDIA encoder (NVENC) drops the last column or
  row of a frame of odd width or height, as saving with OpenH264 does: a
  659x494 frame is saved as 658x494. The encoder is given 4:2:0 chroma.
  Previously, the chroma of the last row of such a frame, and for color
  cameras also of the last column, was not set. The MP4 writer can be told to
  refuse such a frame instead (`NvidiaH264Options::error_if_cropped`).
* Y4M files and MP4 files saved with OpenH264 from a camera with the YUV422
  pixel format are computed from the luma and chroma values of the camera.
  Previously these went through RGB, which rounds and clips, so pixel values
  can differ slightly from those of earlier versions.

### Added

* Releases have experimental packages for Windows (x86_64) and macOS (Apple
  Silicon): a portable `.zip` each, without an installer. They are new and
  much less tested than the Linux packages; see "Installation" in the User
  Guide. Both are listed in the **Downloads** table of the release notes.
* The Windows `.zip` bundles the Basler Pylon shim
  (`pylon-cabi-v1-windows-x86_64-pylon_7.3.0.27189.dll`), so the `pylon` camera
  backend works on Windows once Pylon 7.3.0.27189 is installed.
* Strand Camera uses a Pylon shim library found in the same folder as its
  executable, as the Windows and macOS `.zip` packages ship it. Previously the
  `PYLON_CABI` environment variable had to be set for those packages. An
  explicit `PYLON_CABI` still takes precedence.
* Braid checks the trigger configuration before launching cameras. It rejects
  the unimplemented `DeviceTimestamp` mode and requires a finite
  `periodic_signal_period_usec` of at least 2 µs for `PtpSync`. A zero
  period previously caused a division by zero.
* `PtpSync` triggering takes a `utc_offset_secs` setting: how many seconds the
  cameras' PTP time, which is the time of the PTP grandmaster, is ahead of UTC.
  The default, 0, is right for a grandmaster that sends UTC, such as `ptpd`
  with its preset `masteronly` or `ptp4l` with software time stamping; use 37
  for a grandmaster that sends TAI, as hardware grandmasters normally do. Previously the cameras' PTP time was always taken as
  UTC, so with a grandmaster that sends TAI every trigger timestamp was 37 s
  late and reconstruction latency went unrecorded. The offset used is saved as
  `ptp_utc_offset_secs` in `braid_metadata.yml`. See
  [PTP time, UTC and TAI](https://strawlab.org/strand-braid-api-docs/latest/braid_types/struct.PtpSyncConfig.html#ptp-time-utc-and-tai).
* With `PtpSync` triggering, Strand Camera checks at startup that its camera's
  PTP time is `utc_offset_secs` ahead of the computer's clock, and otherwise
  stops with an error reporting the measured difference. Verify the host
  clock and the grandmaster before changing the configured offset.
* The name of the recording computer's time zone, e.g. `Europe/Berlin`, is
  saved in `.braidz` files as `original_recording_time_zone` in
  `braid_metadata.yml`, and in the header of the CSV files of Strand Camera's
  object detection (`flytrax*.csv`) as `created_at_time_zone`.
  `flytrax-csv-to-braidz` and `braid-offline-retrack` carry it to the files
  they write. The times beside it (`original_recording_time`, `created_at`)
  are unchanged: RFC 3339 with the UTC offset, which older versions and other
  software read as before. The name is left out if the computer cannot name
  its time zone.
* `braid_metadata.yml` in `.braidz` files has `saving_time`, when the file was
  written, in UTC. With `saving_program_name` this tells a file made later
  from a recording (e.g. by `braid-offline-retrack`) from the recording, and
  says when it was made: its `original_recording_time` is that of the
  recording.
* The H.264 metadata in MP4 files recorded by Strand Camera has the time zone
  name as well, as `creation_time_zone` beside `creation_time`.
  `strand-convert` carries it from an MP4 source to its output.
* For a `.braidz` file from before this, the time zone name is taken from
  the first line of `textlog.csv`, where Braid has long written it, and
  reported as `original_recording_time_zone`. This is done only if the
  textlog was written at the recording time (in a file retracked before this
  change it names the time zone of the retracking computer) and that time
  zone has, at the recording time, the UTC offset stored in the file. The two
  can differ, e.g. if Braid was run with the `TZ` environment variable set.
  A file with no `braid_metadata.yml` has no stored offset. If its textlog
  names a time zone, `original_recording_time` is now reported with the offset
  of that time zone and no longer with that of the computer reading the file.
* `braid-offline-retrack --keep-braid-dir-on-fail` keeps the `.braid` directory
  in which the output was being assembled when tracking fails, for inspection.
  Without it the directory is deleted (see "Changed").
* `strand-convert --encoder ffmpeg` encodes with the `ffmpeg` program, which
  must be installed, using the video codec given by `--ffmpeg-codec` (default
  `libx264`). The capture time of every frame is embedded as with the built-in
  encoders.
* `strand-convert --encoder less-avc-lossless-rgb` stores RGB8 input (such as
  an RGB8 `.fmf` file) losslessly in an MP4 file, as 4:4:4 RGB in the H.264
  High 4:4:4 Predictive profile. ffmpeg decodes this bit-exactly; openh264,
  web browsers and most hardware decoders cannot read it, which is why the
  default `less-avc` encoder still stores color as 4:2:0. The MP4 writer offers
  the same as `Mp4Codec::H264LessAvcLosslessRgb`.
* The Windows programs do not need the Microsoft Visual C++ Redistributable
  to be installed: the C runtime is part of each program. (The Basler Pylon
  shim does need the redistributable.)
* Each `.zip` of a release has a checksum file beside it, `<name>.zip.sha256`,
  with which a download can be checked: `sha256sum -c <name>.zip.sha256` (on
  macOS, `shasum -a 256 -c <name>.zip.sha256`).

### Changed

* The welcome message of Strand Camera names the version without the git
  revision, as in `strand-cam 1.0.0`. `strand-cam --version` still shows the
  revision, and the log has it at the `debug` level.
* `braidz-cli --frame-by-frame` shows times of day in the time zone of the
  recording, where the file names it (see `original_recording_time_zone`
  above). Times after a change to or from daylight saving time during a
  recording are then right. It showed every time at the UTC offset of the
  start of the recording, as it still does for a file which names no time
  zone. `--timezone` also takes a time zone name such as `Europe/Berlin`.
* The first line of `textlog.csv` in a `.braidz` file made from a recording
  (by `braid-offline-retrack` or `flytrax-csv-to-braidz`) has the time and the
  time zone of that recording, as `braid_metadata.yml` has. It had the time at
  which the file was made and the time zone of the computer it was made on.
  If the time zone of the recording is not known by name, the line gives the
  UTC offset of the recording time (`UTC_offset_secs`) and no `time_tzname0`.
* A file being written is now named `<name>.partial`, and gets its own name
  only once it is complete. A name without `.partial` therefore always belongs
  to a finished file.
  * Recordings. Strand Camera and Braid write an MP4 recording as
    `<name>.mp4.partial`, with every encoder, and rename it to `<name>.mp4` when
    the recording is finished. If recording is interrupted, what was recorded
    stays under the `.partial` name and nothing is deleted. Previously an
    interrupted recording was left at `<name>.mp4`; one made through ffmpeg
    then played normally but had no capture times embedded, which only its
    sidecar files revealed. A new recording refuses to start over the
    `.partial` file of an earlier one of the same name.
  * `ffmpeg-rewriter-doctor` works with these names. It finishes a recording
    left as `<name>.mp4.partial` with its sidecar files, and renames a
    `.partial` file which is in fact a finished recording. It no longer
    recognizes the files an interrupted recording left with earlier versions
    (`<name>.mp4` with sidecar files, `<name>.mp4-rewritten.mp4`); rename
    `<name>.mp4` to `<name>.mp4.partial` to have such a recording finished.
  * Programs which compute their output from existing data delete their
    `.partial` file if they fail, so a run that fails, is interrupted with
    Ctrl-C or is killed leaves the destination as it was, and an existing
    output is replaced only by a complete new one. A run that is killed leaves
    its `.partial` file behind; the next run to the same destination replaces
    it. Two runs writing to the same destination at once are detected, and the
    second fails. This applies to `strand-convert` (unless
    `--truncate-on-error` is given), `video2rrd`, `braidz-export-rrd`,
    `braid-process-video`, `braidz-mcsc`, `apriltag-track-movie`,
    `create-timelapse`, `fmf export-fmf`, `export-y4m` and `import-images`,
    `dir2zip`, `burn-timestamps` and `mp4-bframe-doctor fix`.
  * A `.braidz` file is written the same way, including at the end of a live
    recording in Braid and Strand Camera. The `.braid` directory it is made
    from is, as before, removed only after that.
* The `pybraidz-chunked-iter` Python package requires Python 3.10 or newer;
  it was 3.8. Its wheels target the Python 3.10 stable ABI.
* `braid-offline-retrack`, `flytrax-csv-to-braidz` and `braid-process-video`
  write no `.braidz` file when they fail, and delete the `.braid` directory in
  which they were assembling it. They also refuse to start if that directory
  already exists.

* Every field of the object detection configuration
  (`point_detection_config` in a Braid `.toml` config, `ImPtDetectCfg` in the
  API) now has a default, so a configuration need only list the parameters it
  actually changes. Previously all fourteen fields were required as soon as the
  section was present. Misspelled parameters are still rejected.
* Dates and times are handled with the `jiff` crate instead of `chrono`. File
  formats and filenames are unchanged, with one visible difference: a time
  written as text (in `braid_metadata.yml`, CSV and YAML headers, `.srt`
  sidecar files and H.264 metadata) no longer has its fractional seconds
  padded with trailing zeros, e.g. `17:41:58.5+01:00` rather than
  `17:41:58.500+01:00`. Both are valid RFC 3339 and old files are read as
  before. In filename templates `%f` remains nanoseconds as nine digits. For
  users of the crates: a UTC instant is a `jiff::Timestamp`, a time with a
  fixed UTC offset is a `jiff::ZonedDateTime`, and a duration is a
  `jiff::SignedDuration`. `strand-datetime-conversion` gained helpers for
  reading and writing RFC 3339 times with a UTC offset.
* TOML files are read and written with version 1 of the `toml` crate; it was
  0.5. This is the parser of Braid `.toml` configuration files, of tracking
  parameter files and of the object detection settings saved in `.braidz`
  files (`feature_detect_settings/<camera>.toml`). Existing files are read as
  before, and earlier versions read the files written now; the settings in a
  `.braidz` file differ only in a blank line before the `valid_region` table.
  An error in a `.toml` file is reported with the line it is in. The parser
  also accepts the additions of TOML 1.1, such as an inline table spread over
  several lines; a file using them is not read by earlier versions.
* `braid-default-config` and `braid-show-config` print the sections in the
  order `[mainbrain]`, `[trigger]`, `[[cameras]]` and the settings of each in
  the order in which they are defined; everything was sorted alphabetically.
  A number is printed as it was set: `alpha = 0.01` was printed as
  `alpha = 0.009999999776482582`. The output is read as before, by this and
  by earlier versions.
* YAML is read and written with the `serde-saphyr` crate, through the new
  `strand-yaml` crate; it was `serde_yaml` 0.9, which is no longer maintained
  and brought the C library `libyaml`, translated to unsafe Rust, into every
  program. This concerns `braid_metadata.yml` in `.braidz` files, the header
  of the CSV files of Strand Camera's object detection (`flytrax*.csv`) and of
  April Tag detection, camera calibration `.yaml` files, and the settings
  shown as text in the Strand Camera browser UI. Existing files are read as
  before. What is written differs in three details:
  * A string which needs quotes has double quotes (`serial: "22149788"`); it
    had single quotes. A time, such as `original_recording_time` in
    `braid_metadata.yml`, is written without quotes as before, so PyYAML
    still reads it as a date and time.
  * A number in exponent notation is written `1.0e-9`; it was `1e-9`, which
    PyYAML reads as text.
  * The region of the LED trigger settings in the Strand Camera browser UI
    (`led_on_shape_pixels`) is shown as `Circle:` with its values below; it
    was `led_on_shape_pixels: !Circle`. Text in the earlier form, pasted into
    the UI or sent by a program as `CamArgSetLedProgramConfig`, is read as
    before. An earlier version does not read the new form.

  Earlier versions read everything else written now. A YAML document of more
  than 250,000 nodes is refused; no file of Strand Camera or Braid comes near
  that. `serde_yaml` is still built, as a dependency of the
  `serde-serialize` feature of `opencv-ros-camera`, but nothing outside of
  tests reads or writes YAML with it.
* braid-mvg: the error variant `MvgError::SerdeYaml` is removed; the crate
  itself never read or wrote YAML.
* CBOR is written and read with the `cbor2` crate; it was `serde_cbor`, which
  is no longer maintained. This is the encoding of the detections which
  Strand Camera sends to Braid for each frame, and of the image moments which
  Strand Camera sends by UDP (ImOps detection). The bytes sent are the same as
  before, so Strand Camera and Braid of this version work with those of
  earlier versions, and a device receiving image moments sees no difference.

### Fixed

* The `creation_time` in the H.264 metadata of an MP4 file keeps the UTC
  offset it was given. It was rewritten with the offset of the computer
  writing the file. That was the same thing for a recording, but not for
  `strand-convert`, which saved a `--creation-time` given with one offset, or
  the start time of a source recorded in one time zone, with the offset of the
  computer doing the conversion (the time itself was right). The same applied
  to finishing an interrupted ffmpeg recording on another computer.
* Times after 2038-01-19 are converted to the floating point representation
  used in `.braidz` and `.fmf` files correctly. Previously the seconds were
  truncated to 32 bits.
* A `Polygon` `valid_region` now masks as drawn rather than as the convex hull
  of its vertices, so concave outlines are honored. The vertices are read as a
  ring in the order given, in either winding direction. A ring that crosses
  itself (including a convex polygon whose vertices are listed out of order)
  has no well-defined interior and keeps the previous convex-hull reading, so
  any polygon that used to produce a sensible mask is unchanged. The browser
  interface already drew the outline this way, so the displayed region and the
  masked region now agree.
* A `Polygon` `valid_region` with fewer than three distinct vertices, or with
  all vertices in a line, is now reported as a configuration error instead of
  panicking inside the geometry library.
* `braid-offline-retrack` no longer writes a truncated `.braidz` file, which
  looked complete, when the input data could not be read to its end. It
  previously wrote one and then panicked.
* `strand-cam` finds the Pylon shim beside it, and `braid-run` the `strand-cam`
  beside it, also when the program was started through a symbolic link in
  another directory, as a package manager may install it. On macOS and Windows
  they looked only in the directory of the link.

### Removed

* `fmf export-mp4`. Use `strand-convert -i <movie.fmf> -o <movie.mp4>`, which
  does the same conversion and also offers ffmpeg's encoders. `export-mp4`
  could not be run without `--codec`, because its default codec was one it did
  not accept.
* `braid_types::PtpStamp` no longer converts to and from `chrono::DateTime`
  with `TryFrom`, which assumed UTC. Use `PtpStamp::to_utc` and
  `PtpStamp::from_utc`, which take the seconds PTP time is ahead of UTC.
  `flydra2::ConnectedCamerasManager::new` and `::new_single_cam` take the
  `PtpSyncConfig` instead of just its period.
* Removed the `flydra-pt-detect-cfg` crate. Its only export,
  `default_absdiff()`, is now `ImPtDetectCfg::default()` in
  `flydra-feature-detector-types`, which is also what serde fills in for
  omitted fields.

## 1.0.0-rc.6 - 2026-07-25

### Added

* Added a latency measurement harness (`braid/braid-sim/latency/`) that runs
  Braid live tracking on simulated cameras and reports end-to-end latency
  percentiles from both the model-server event stream and the recorded
  `.braidz`. Baseline on an idle machine: ~1 ms typical, <4 ms worst case.
* Added the packaged `ffmpeg-rewriter-doctor` command, which finishes MP4
  recordings whose timestamp-embedding rewrite was interrupted by a crash. Such
  a recording is left with its capture times only in the temporary
  `-ffmpeg-rewriter.srt` sidecar (and possibly a partial
  `.mp4-rewritten.mp4`); `check` reports them and `fix` embeds the timestamps
  and metadata into the MP4 as closing the recording normally would have. The
  group of pictures in progress at the moment of the crash has no recorded
  timing and is dropped; how many frames were kept is reported. Recordings whose
  MP4 ffmpeg itself never finalized, including those still being written, are
  reported and left untouched.

  The same repair is available as `ffmpeg_rewriter::{inspect, repair,
  find_interrupted}`.
* Added the packaged `mp4-misp-inserter` command, which embeds per-frame
  `MISPmicrosectime` timestamps from a companion `.srt` file into an existing
  H.264 MP4 without decoding or re-encoding it. Original sample timing,
  including B-frame composition offsets, is preserved. If the timing source is
  damaged or ends early, the command keeps a playable output truncated at the
  last covered complete GOP and reports failure unless `--allow-truncated` is
  specified.

### Changed

* ffmpeg H.264 recording no longer forces `-bf 0`; B-frame selection is left to
  the encoder by default now that the built-in decoder handles reordered
  streams. An explicit maximum can still be configured when required.

### Fixed

* `mp4-writer` now retains its recording state after an H.264 sample write
  fails, allowing `finish()` to retry buffered data and finalize a recoverable
  truncated MP4 once the underlying output is writable again (for example
  after a disk-full error is resolved).
* Malformed `.srt` sidecars now produce an error with the file path and
  approximate line number instead of panicking during parsing.
* Closing an ffmpeg-based MP4 recording now fails loudly if the capture times it
  logged do not cover every encoded frame, instead of silently renaming a
  frame-short rewrite over the complete recording. The original video and its
  sidecars are left in place, so `ffmpeg-rewriter-doctor` can finish the job.
* An `.srt` timing sidecar cut off mid-entry — as a process killed while writing
  one leaves it — no longer panics when read. Such an entry has no usable
  timestamp, so it and everything after it are now treated as timing the file
  does not have, which is reported as a truncation (with the line it starts on)
  in the same way as an `.srt` that simply ends early.
* `strand-cam-bui-types` now enables serde's standard-library support itself,
  fixing builds of downstream projects that consume the crate from source.
* The Ubuntu installer zip's README now substitutes the actual generated `.deb`
  filename into its installation command instead of carrying a stale,
  hard-coded release filename.
* The built-in OpenH264 decoder now decodes H.264 streams containing B-frames
  (rc.5 claimed the decoder cannot decode them, but OpenH264 has supported
  B-frame decoding since v2.2 in 2022; the vendored copy is v2.6). The failure
  was in how we drove the decoder: with B-frames it buffers pictures to reorder
  them into display order, and our decode loop force-flushed it whenever a call
  returned no picture, evicting reference frames mid-stream (`dsOutOfMemory` /
  `dsNoParamSets` errors on every B-frame). The decoder now runs without
  mid-stream flushing, each output picture is paired back with its frame (and
  its timestamp) by display rank, and pictures still buffered at end of stream
  are drained. Decoded pixel content and frame order are pinned by tests
  validated bit-exactly against ffmpeg. Decode-failure hints no longer blame
  B-frames or recommend `-bf 0`; non-4:2:0 chroma remains unsupported.
* The `reconstruct_latency_usec.hlog` histogram now measures the latency until
  the tracker produces each estimate rather than until the disk writer dequeues
  it, eliminating a spurious 20–100 ms tail caused by the writer's periodic
  flush. Also, under fake synchronization (simulated and emulated cameras),
  trigger timestamps are now populated at all, so this histogram is no longer
  empty in such runs.
* Fake synchronization now anchors each camera's frame numbering to a common
  clock epoch instead of packet arrival order, fixing a race in which some
  cameras could synchronize one frame late (adding a one-frame-period latency
  floor and pairing observations captured 10 ms apart).
* The machine-wide lock serializing `trunk build` invocations now records the
  holder's PID and is stolen as soon as that process is gone, instead of
  stalling every build on the machine for up to 30 minutes when a build script
  was killed while holding it (as rust-analyzer routinely does on file save).

## 1.0.0-rc.5 - 2026-07-05

### Added

* Recording to ffmpeg (`ffmpeg -c:v libx264` and the other ffmpeg codecs) now
  accepts color and Bayer input directly. Frames are piped to ffmpeg as raw
  video in their native pixel format (Mono8, RGB8, YUV422, and the Bayer8
  formats), letting ffmpeg do any conversion the encoder needs instead of
  converting on our side. Previously RGB8/YUV422 were down-converted before
  encoding and Bayer was rejected outright.
* Added `mp4-bframe-doctor`, a command-line tool that inspects `.mp4` and raw
  Annex B `.h264` files for B-frame timing problems. Its `check` command
  diagnoses affected files using the bitstream picture order count (POC), and
  its `fix` command repairs a file in place by reassigning the captured
  timestamps to frames by display rank and writing correct `ctts` composition
  offsets and a fresh SEI.

### Changed

* The default MP4 codec used when NVENC hardware encoding is unavailable is now
  `ffmpeg -c:v libx264` instead of OpenH264.
* ffmpeg H.264 output now defaults to 4:2:0 chroma (`-pix_fmt yuv420p`) with
  B-frames disabled (`-bf 0`) so that the built-in OpenH264 decoder used across
  the tools can play the resulting files. OpenH264's decoder supports neither
  non-4:2:0 chroma nor B-frames; explicit codec-argument overrides still take
  precedence.

### Fixed

* A failed MP4 recording (for example an unsupported pixel format, or an NVENC
  session that fails to open on Blackwell GPUs) now aborts just the recording
  instead of crashing the whole Strand Camera process
  (https://github.com/strawlab/strand-braid/issues/29). The background
  movie-writer error path no longer panics and poisons its error mutex on the
  first error.
* Reading H.264 out of MP4 files with the built-in OpenH264 decoder now works:
  the SPS/PPS parameter sets stored in the MP4 `avcC` box are prepended ahead of
  each IDR frame (they are not inline in the sample data as they are for Annex B
  streams), which previously failed with `dsNoParamSets`. When a stream still
  cannot be decoded, the failure hint now names the unsupported feature(s) —
  non-4:2:0 chroma and/or B-frames — and recommends re-encoding with `-pix_fmt
  yuv420p -bf 0`.
* B-frame recordings written through the ffmpeg re-mux path now play back in the
  correct order. `mp4-writer` can now carry per-sample decode durations and
  composition offsets (`ctts`), so decode-order input is no longer scrambled
  into an out-of-order presentation.
* Entering fullscreen now fills the screen regardless of the selected video zoom
  mode; previously a fixed zoom (e.g. 25%) kept the content at that pixel size
  in fullscreen.
* The keyboard focus ring on record/label widgets no longer appears when the
  widget is clicked with the mouse (it now uses `:focus-visible`).

## 1.0.0-rc.4 - 2026-07-01

### Fixed

* The prebuilt `1.0.0-rc.3` binaries panicked on startup with "empty identifier
  segment in build metadata"
  (https://github.com/strawlab/strand-braid/issues/27). The release build could
  not embed the git commit hash, producing a malformed version string that the
  automatic version check then failed to parse. The build now embeds the hash
  reliably and the release fails rather than shipping a binary without one.
  Builds made outside a git checkout must supply the revision via the
  `STRAND_BRAID_GIT_HASH` environment variable.

## 1.0.0-rc.3 - 2026-06-29

### Added

* The browser UIs of Braid and of standalone Strand Camera have a "Quit"
  button (with a confirmation dialog which warns when recording is active).
  Braid's quit button gracefully stops the whole system: recording is stopped
  and files are closed, all connected cameras quit, and then Braid itself
  exits. When Strand Camera runs under Braid, its own quit button is hidden;
  use Braid's.
* The Braid browser UI can now show a live preview of each connected camera,
  including detected points, without leaving the Braid UI. The camera list is a
  dense grid of per-camera tiles, each with a "live" toggle. Live tiles stream
  the camera's view through Braid's existing camera proxy; non-live tiles show
  a grayed-out placeholder and consume no camera or network resources.
* Added a `webcam` camera backend for consumer webcams (UVC and similar), using
  the operating system's native capture interface (V4L2, AVFoundation, or Media
  Foundation). It is intended as a development convenience so that Strand Camera
  can run without machine-vision hardware. Select it with `strand-cam
  --camera-backend webcam`. Webcams do not support hardware triggering, exposure,
  gain, or frame-rate limiting, so they are not suitable for synchronized
  multi-camera 3D tracking with Braid.
* Running `braid` with no command (or `braid help`) now lists the available
  `braid-<command>` subcommands discovered on the system, and an unknown command
  (e.g. a typo) prints the same list instead of a low-level "No such file or
  directory" error.
* Added `strand-cam --list-cameras`, which prints the cameras available for the
  selected `--camera-backend` (their names, models, and serials) and exits
  without launching the application or opening a browser. The printed name is
  the value to use with `--camera-name` or as a camera `name` in a Braid
  configuration file, so camera names can be discovered without launching a
  camera per terminal.
* Added `braid-sim-bench`, a reproducible scaling/timing benchmark for Braid's
  in-process 3D tracking core. It sweeps a grid of camera and insect counts,
  reports tracker throughput (frames/s and real-time factor), and writes CSV.
  Build it with
  `cargo run -p braid-sim --features inprocess --bin braid-sim-bench`. A
  companion `braid-sim-plot` binary renders the CSV into SVG scaling plots.
* The automatic version check now shows an "update available" banner in the
  browser UI (with a link to release notes/downloads), instead of only writing
  to the log. Braid now performs this check too (previously only Strand Camera
  did); under Braid, the notice appears once in the Braid UI rather than in every
  camera tile. The version-check response gained an optional `url` field for the
  link; older clients ignore it. The flydratrax build now uses the same
  version-check endpoint as every other build.

### Changed

* Several `strand-cam` command-line flags were renamed to standard kebab-case
  for consistency: `--mp4_filename_template`, `--fmf_filename_template`,
  `--ufmf_filename_template`, and `--force_camera_sync_mode` are now
  `--mp4-filename-template`, `--fmf-filename-template`, `--ufmf-filename-template`,
  and `--force-camera-sync-mode`. The underscore spellings are no longer
  accepted. Flags used by Braid to launch Strand Camera (`--camera-name`,
  `--braid-url`, `--camera-backend`) are unchanged.

### Fixed

* Frame-rate estimation now prefers the trigger timestamp, falling back to the
  camera's hardware (device) timestamp when no trigger is in use, and only then
  to the host clock (with a one-time warning). The trigger timestamp is derived
  from the trigger / clock model and is available whenever a trigger is
  configured, so it covers more cases than the raw device timestamp (some
  cameras expose no usable hardware timestamp). Previously the rate was always
  estimated from the host grab time, which under load is bunched (the driver
  buffers frames and the host grabs them in bursts), reading several times too
  high. A too-high frame rate makes the tracker's `dt = 1/fps` too small,
  shrinking the process noise into an overconfident motion prior that rejects
  real detections — which could drop live tracking and fragment trajectories
  (observed live as hundreds of short tracks that retracking recovered as a few
  long ones). Both the trigger and hardware timestamps reflect the true
  acquisition time and are immune to host-side buffering; the host-clock
  fallback applies when neither is available (e.g. an untriggered webcam).
* The Vimba (Allied Vision) backend now reports a clean error instead of
  aborting the process when the Vimba SDK cannot be initialized (for example
  when the SDK is not installed). When the failure is the common
  `VmbErrorNoTL` ("no transport layer") caused by `GENICAM_GENTL64_PATH` not
  pointing at the Vimba GenTL transport layers, the error includes a hint to
  finish the Vimba SDK installation (run its `Install_GenTL_Path.sh`). The
  installation docs now document this step.

## 1.0.0-rc.2 - 2026-04-26

### Added

* The support of Basler's cameras via their Pylon library is moved to a shim
  library to decouple the main codebase from the Pylon library.
* Save video to .mp4 files in Strand Camera (instead of .mkv files). Update
  Braid, `braid-process-video`, `strand-convert`, and other utilities to use
  MP4. Video is encoded with the H.264 codec and metadata, including precise
  timestamps, are stored in the h264 stream. To do compression, the [openh264
  encoder](https://github.com/cisco/openh264) is always available. With
  [appropriate NVENC
  hardware](https://developer.nvidia.com/video-encode-and-decode-gpu-support-matrix-new),
  hardware-accelerated encoding is also supported. Ffmpeg is also available when
  installed, allowing use of hardware encoding on a variety of platforms.
* Add ability for a single Strand Camera instance to perform 2D tracking in
  multiple mini arenas simultaneously. Inspired by
  [MARGO](https://github.com/de-Bivort-Lab/margo). Trajectories are confined to
  individual mini arenas. Automatic camera calibration can be performed by
  making use of April Tags embedded in the arena walls.
* Support PTP synchronized cameras without external triggering hardware. Tested
  with Basler Ace2 GigE cameras.
* Added support for Allied Vision Technologies cameras using the Vimba X
  driver. In the braid .toml configuration file, specify the camera with
  `start_backend = "vimba"`.
* Braid can now start saving MP4 files in all cameras with a single button.
  Furthermore, additional support for post-triggering of all cameras can be
  done.
* Support for [Rerun](https://www.rerun.io) to visualize data. If the
  environment variable `RERUN_VIEWER_URL` is set, Braid will attempt to connect
  to the rerun viewer at this address. A new utility (`braidz-export-rrd`)
  converts .braidz files (and, if specified, also multi-camera .mp4 videos) into
  a .rrd file for viewing with the Rerun viewer.
* Implementation of Rust-based calibration programs, eliminating the need to use
  Python flydra scripts. Updated
  https://strawlab.github.io/strand-braid/braid_calibration.html to describe the
  new tools.
* Native Rust port of
  [MultiCamSelfCal](https://github.com/strawlab/MultiCamSelfCal). Camera
  self-calibration from a `.braidz` file no longer requires Octave. The
  `braidz-mcsc` program can now run the full calibration pipeline entirely in
  Rust, including a bundle-adjustment refinement step.
* New light mode for browser UI. Selection between dark and light mode is done
  according to browser and OS preferences.
* Live view video field has new viewing modes, namely "25%", "50%" and "100%"
  scaled modes in addition to the existing "Fit" mode. Also "Rotate CW" and
  "Rotate CCW" buttons were added.
* New `burn-timestamps` utility that reads the precise timestamps stored inside
  Strand Camera MP4 files and renders them as a text overlay in a new output
  video.
* New `video2rrd` utility that converts Strand Camera MP4 video files to the
  Rerun `.rrd` format, including support for connecting directly to a running
  Rerun viewer.
* Substantial improvements to the `braid-process-video` program for processing
  saved videos and data.
* Braidz Viewer website at https://braidz.strawlab.org/ can be installed as a
  [Progressive Web App
  (PWA)](https://developer.mozilla.org/en-US/docs/Web/Progressive_web_apps/Guides/What_is_a_progressive_web_app).
  When the Braidz Viewer is installed locally, double-clicking on a `.braidz`
  file will open it in the app automatically.
* `show-timestamps` now supports SRT subtitle output (`--srt` option), making
  it easier to load frame-accurate timestamps in third-party video players.
* Strand Cam defaults to including the camera name in the saved MP4, FMF, uFMF,
  and April Tags .csv.gz files.
* Added support to save raw, uncompressed video to the MP4 container format.
* Save camera gamma to MP4 files.
* On systems with an Nvidia GPU, set the default encoding for MP4 video saving
  to H264 using NvEnc hardware.
* Provide binaries for Ubuntu 24.04 LTS Noble Numbat.
* Build for Ubuntu 22.04 (Jammy)
* Build support for Ubuntu 26.04 LTS.
* Binary release compiled with Basler Pylon version 7.3.
* Added support for building Strand Camera with Basler Pylon on aarch64 (ARM64)
  architecture.
* Security of web sessions is simplified. Braid and Strand Camera now use a
  cookie signing secret which is persisted to disk and does not require the user
  to set. A token is needed for the first request via HTTP but typically the
  token-free URL can be used for subsequent requests.
* For Strand Cam and Braid, simplify defaults so that `cargo build --release` is
  as close to just working as possible. The browser frontends still need to be
  built but an explicit compile time error is shown if this remains to be done.
* `braid` CLI now has a `help` subcommand.

### Changed

* No longer saves .mkv files. (Will now save .mp4 files instead.)
* MP4 and FMF files use frame timestamps computed from the triggerbox device if
  available.
* When saving MP4, FMF and April Tag CSV files, default filenames include the
  camera name.
* Braid no longer runs an in-process strand-cam but rather launches a child
  process for each camera. This enables support of other camera drivers and will
  enable braid to run with cameras from multiple vendors. This builds off the
  remote camera support.
* Remote cameras for braid are specified using `start_backend = "remote"` in the
  `[[cameras]]` section of the Braid `.toml` configuration file. (To update,
  replace `remote_camera = true` with `start_backend = "remote"`. The default
  setting is now `start_backend = "pylon"` to enable Basler Pylon cameras to
  continue with existing Braid `.toml` configuration files.)
* Parameter `fps` for `FakeSync` trigger mode renamed `framerate`.
* Rename command line program `offline-retrack` to `braid-offline-retrack`.
* Rename command line program `strand-cam-offline-kalmanize` to
  `flytrax-csv-to-braidz`.
* Removed `packet_capture_dump_fname` Braid configuration parameter.
* Removed the Python `flydra` submodule. All calibration functionality that
  previously depended on it is now implemented in Rust.
* GStreamer plugins (`gst-plugin-apriltag`, `gst-plugin-nvargustime`) extracted
  into their own dedicated repositories.
* Web frontend build tooling switched from `wasm-pack` to
  [`trunk`](https://trunkrs.dev/).
* Repository reorganized into thematic subdirectories: `braid/`, `geometry/`,
  `im-proc/`, `strand-cam/`, `braidz/`, `web/`, `utils/`, and `media-utils/`.
* Migrated all crates to Rust edition 2024.
* Version 1.0.0 — first major release. The jump from 0.x reflects the maturity
  and long-term stability of the software.
* Web UI frontends are now automatically built when using `cargo build` for Strand Cam and Braid. This is
  done with the `trunk` tool, which is now a build dependency. If the web UI
  has not yet been built, an explicit compile-time error is shown with instructions
  on how to build the web UI.

### Fixed

* Fixed a bug in which a remote camera could not be connected to by braid when
  launched on a remote computer.
* The `alpha` parameter in the feature detector was inadvertently ignored. This
  has been corrected. Thanks to Antoine Cribellier for noticing this.
* PTP synchronization: Strand Camera now waits for the PTP clock to converge
  before starting camera acquisition, improving timestamp accuracy in
  PTP-synchronized setups.
* When saving MP4 files, the maximum framerate parameter is respected.
* Increased the default size of the buffer used to save data to disk to 10000
  from a previous value of 10. Additionally, made this value configurable by
  creating a new parameter `write_buffer_size_num_messages` in the `[mainbrain]`
  section of the Braid `.toml` configuration file.
* `braid-process-video`: Fixed braidz output file generation, which previously
  produced incorrect output.
* Browser caching is turned off. This reduces disk usage.

## 0.11.1 - 2021-12-04

### Added

* Update build for Ubuntu 20.04 `.deb` to specify the exact Pylon version
  dependency to the package manager.

### Changed

* Update build for Ubuntu 20.04 `.deb` to use Pylon 6.2.0.

### Fixed

* Restore the checkerboard calibration to the web browser UI. (This was
  inadvertently disabled in a code reorganization.)

## 0.11.0 - 2021-12-02

### Added

* The software is released now as a single `.deb` package for Ubuntu 20.04 which
  includes the main applications (Braid and Strand Camera) in addition to
  numerous smaller utility programs.

* New program `braid-process-video` to process multiple simultaneously recorded
  MKV and FMF videos. Optionally, when a simultaneously recorded .braidz file is
  available, the data in the .braidz is used to directly indicated temporally
  synchronized frames. Without the .braidz file, an algorithm attempts to match
  frames acquired exactly synchronously, but the algorithm is imperfect.

* MKV videos now save timestamps with microsecond precision. (Previously was
  millisecond precision.)

* Support for "remote cameras" in Braid. A remote camera can be used to connect
  cameras on separate computers over the network to an instance of Braid. One or
  more instances of Strand Camera can thus run on computers other than the
  computer on which Braid is running.

* Implement loading all camera node map settings from a file. For Braid, this is
  specified in the `[[cameras]]` section with the `camera_settings_filename`
  key. For Strand Cam, set this with the `--camera-settings-filename`
  command-line argument.

* Braid stores the camera settings for each camera determined with Strand Camera
  was started into the newly created `cam_settings` directory inside the
  `.braidz` file.

* Braid stores the feature detection settings for each camera determined with
  Strand Camera was started into the newly created `feature_detect_settings`
  directory inside the `.braidz` file.

* On linux, Basler Pylon backend checks for resource limits for USB memory
  (`/sys/module/usbcore/parameters/usbfs_memory_mb`) and file descriptors
  (`ulimit`) warns if they are likely too low and suggests how to increase
  limits.

* MKV videos now save the camera name as metadata in the segment title field.

* MKV, FMF, and uFMF videos have the camera name in the filename when saved with
  Braid.

* When saving MKV videos, automatically trim pixels to fit divisible-by-two
  requirements for VPX video encoders.

* Backport to Pylon 5 for Basler cameras. This is not enabled by default but can
  be useful to debug issues dependent on driver version.

* Validate that triggerbox works in Windows.

* April Tag detection works in Windows.

* For debugging, enable ability to capture raw feature detections directly from
  Strand Cam in Braid by the new configuration parameter
  `packet_capture_dump_fname` which specifies a filename into which the data is
  stored.

* Basler cameras automatically set the stream grabber `MaxTransferSize`
  parameter to its maximum possible value. This can be disabled by setting the
  `DISABLE_SET_MAX_TRANSFER_SIZE` environment variable.

### Fixed

* Fixed computation of triggerbox pulse time and consequently estimated latency.
  There were two problems in the previous implementation, and both are now
  fixed. First, the triggerbox firmware has a bug in which two pulses are
  counted before electrical pulses were actually, physically emitted from the
  device. Secondly, the braid-triggerbox crate prior to 0.2.1 mis-calculated the
  estimated time at which the trigger pulse counter was read.

* Fixed segmentation fault that sometimes happened on program exit.

### Changed

* Removed runtime compatibility with old flydra v1 camera nodes and mainbrain.
  This had not been tested in many releases and likely didn't work anyway. This
  required some custom serialization and deserialization code, which has now
  been removed. (Braid communication between Strand Cam and the mainbrain is
  currently done with CBOR encoded data.)

## 0.10.1 - 2021-07-26

### Added

* Camera calibration for Braid can now be in the pymvg .json file format (or
  continue to remain in the flydra .xml file format).

## 0.10.0 - 2021-07-02

### Added

* Cameras automatically synchronize in `braid`.

* Braidz parsing is done by a single implementation in the `braidz-parsing`
  crate. This transparently handles `.braidz` files or `.braid` directories as
  well as uncompressed `.csv` files or compressed `.csv.gz` files.

* In `strand-cam` a camera calibration can be loaded with the
  `--camera-xml-calibration` or `--camera-pymvg-calibration` command-line
  arguments.

* Use of the human-panic crate to enable better error reporting from users.

### Changed

* For the `strand-cam-offline-kalmanize` program, the `--output` (or `-o`)
  command line argument now MUST be a filename ending with `.braidz`.
  (Previously, it was a `.braid` directory name which would implicitly get
  converted to the corresponding `.braidz` file. For example, `foo.braid` was
  given on the command line and `foo.braidz` was saved. Now, use `foo.braidz`.)

* The Kalman filter implementation used for tracking in Braid now uses the
  Joseph form method to calculate covariance. This improves robustness. See
  https://github.com/strawlab/strand-braid/issues/3.

* Error handling is now performed by the `anyhow` and `thiserror` crates in
  place of the `failure` crate.

* Asynchronous task handling was updated to `tokio` 1.0 from 0.2.

### Fixed

* When saving data with `braid`, the textlog and experiment info files are saved
  uncompressed and are flushed to disk after initial writing. Therefore, less
  data is stored in memory as the program runs. This works around a bug in
  which, if the program crashes due to a panic, some data scheduled to be
  written to a .gz file is lost.

## 0.9.1 - 2021-06-22

### Fixed

* Braid zip archive files (`.braidz` files) containing large files could become
  corrupt (https://github.com/strawlab/strand-braid/issues/5). This was fixed.

## 0.9.0 - 2021-01-04

### Added

* When braid is run without a hardware trigger box listed in the .toml config
  file, it will allow running in a "fake synchronized" mode in which most
  aspects of a triggerbox are emulated. If precise synchronization is not
  necessary, this should enable tracking without synchronization hardware. It
  also opens the door to using hardware which cannot be precisely synchronized
  such as inexpensive cameras without the ability to have an external trigger.

### Fixed

* Checkerboard calibration in strand-cam is much faster and uses sub-pixel
  corner localization. It should behave identically to the calibration in ROS
  camera_calibration.calibrator.MonoCalibrator now.

### Changed

* The log output format has changed slightly as we are now using the
  [tracing](https://crates.io/crates/tracing) library for logging.
* Migrate some error handling to the `thiserror` and `anyhow` crates (from the
  `failure` crate). To continue to provide tracebacks when the RUST_BACKTRACE
  environment variable is set, binaries for release are build with rust nightly
  from 2021-01-03.
* Several of the internal crates have been individually licensed under
  Apache-2.0/MIT or similar licenses.

## 0.8.2 - 2020-12-04

### Fixed

* Support Basler Ace2 cameras

## 0.8.1 - 2020-11-15

### Fixed

* force MKV frame width to be power of 2 when saving in strand-cam.
* fix braidz parser not to fail on "unknown" fps.
* revert to use NVENCAPI_VERSION 8 to support older drivers.

## 0.8.0 - 2020-11-03

### Added

* Update to Pylon 6.1.1
* Raise error dialog in strand-cam browser UI if frame processing is falling behind frame production
* Rewritten tracking core. (Numerically it produces similar or identical results, but the code is much better organized for future updates.)
* Several small feature and bug fixes.

### Changed

* For encoding h264 video, use NVENCAPI_VERSION 11, which is recent from nvidia.

## 0.7.4 - 2020-03-01

### Added

* [strand-cam] Support online detection of April Tags and saving results
  to .csv file.

* [strand-cam] Shutdown nicely when receiving SIGTERM (in addition to previous support
  for shutdown on SIGINT when Ctrl-C happens)

* [braid] Shutdown nicely when receiving SIGTERM (in addition to previous support
  for shutdown on SIGINT when Ctrl-C happens)

* Added new demo script [`./scripts/change-tracking-settings-demo.py`](./scripts/change-tracking-settings-demo.py).

* Many internal libraries updated to latest release to support rust async. This
  includes updating to tokio 0.2 and hyper 0.13. No regressions have been seen
  in testing.

### Changed

* [strand-cam] .zip file with .deb packages is renamed to
  `rust-cam-xenial-debs-build-${CI_COMMIT_SHA}`

### Note on version numbers

Version 0.7.3 was not publicly released but was internally released on
2019-12-02. It differed from the 0.7.2 release only in that it allows disabling
the Kalman filter based tracking in the camtrig variant of strand-cam

## 0.7.2 - 2019-12-02

### Added

* [strand-cam] Print backtraces for some errors, even without RUST_BACKTRACE
  environment variable being set.

* [braidz.strawlab.org] Link to main braid page at https://strawlab.org/braid

### Fixed

* [strand-cam] Shutdown nicely when receiving Ctrl-C.

* [braid] Shutdown nicely when receiving Ctrl-C, including finishing saving
  of .braid directory into .braidz file.

* [braid] Fix UI to blink when saving .braidz file. Fix UI to show ".braidz
  file" (instead of ".braid directory").

* [braidz.strawlab.org,compute-flydra1-compat] Make .braidz parsing more robust.
  In particular, if a recording was terminated abruptly, the internal CSV files
  may have an error in the final row. In that case, now we skip the final row
  rather than returning an error.

## 0.7.1 - 2019-11-25

### Changed

 * [strand-cam] change Event Source URL to `/strand-cam-events` (changed from
   `/strand-camevents`, which was a typo. Originally this was `/fview2-events`).
   The event name is also changed to `strand-cam` (changed from `bui_backend`).

 * [braid] change Event Source URL to `/braid-events` (changed from
   `/events`). Note that this does not affect the realtime pose events, which
   are at a different URL and remain at `/events`. The event name is also
   changed to `braid` (changed from `bui_backend`).

### Added

* [strand-cam, braid] In UI page, title and info link to Straw Lab website. A
  "loading..." indication is shown prior to main UI being loaded.

* [braid] Allow setting uuid in experiment_info table via HTTP call.

* Decreased logging level for many messages to reduce console spam.

### Fixed

* [strand-cam] Do not print information about how to workaround a VLC bug by
  copying the h264 stream using ffmpeg. We discovered that this will lose
  precise timestamps and so it is dangerous and should not be done.

* [braid] Do not crash when attempting 3D tracking and some cameras are not in
  the calibration. (The data from these cameras will simply not contribute to
  3d tracking.)

* [braid] Prevent occasional crash with the involving triggerbox_comms thread.

### Note on version numbers

Version 0.7.0 was not publicly released but was internally released on
2019-11-21. Internal testing revealed bugs that were fixed before the 0.7.1
release.

## 0.6.0 - 2019-10-25

### Fixed

* [braid] Fixed some a bug in which Braid would crash due to a
  `NotDefinitePositive` error when doing 3D tracking.

## 0.5.0 - 2019-10-22

### Added

* [strand-cam] On systems with NVIDIA graphics cards, enable recording to H264
  encoded MKV files using hardware encoding, thus using hardly any CPU
  resources.

# ------------------------------------------------------------------------

## unreleased

### Fixed

* Do not draw an orientation in web browser when no theta detected.

### Added

* Added `Polygon` to possible `valid_region` types.
* Updated to use libvpx 1.8 for encoding MKV videos.
* Add checkerboard calibration within fview2

### Changed

* `flydra2` now saves all output as `.csv.gz` (not `.csv`) files.

## 0.20.29 - 2019-06-06

### Changed

* For `fview2` (all variants), build with jemalloc memory allocator. This
  appears to fix a "corrupted size vs. prev_size" error.

## 0.20.28 - 2019-06-01

### Added

* Created several ROS launch example files. They are in this repository in the
  `ros-launchfile-examples` directory.

### Fixed

* Fixed some bugs in the way .mkv files were created. There was a bug in which
  recordings longer than ~30 minutes were truncated at ~30 minutes. And another
  bug was that, when viewing the recorded video, skipping to a particular point
  in time and viewing the total duration did not work. With some light testing,
  these should both be fixed now.
* Fixed setting of acquisition frame rate on older GigE cameras.
* Provide mime type for .js files in fview, which stops browser warning about
  empty mime type.

### Changed

* For `fview2` (all variants, Pylon drivers), upgrade Pylon to version
  5.2.0.13457.
* In `flydra2-mainbrain`, changed the `--addr` command-line argument to
  `--lowlatency-camdata-udp-addr`.

## 0.20.25 - 2019-03-25

### Changed

* In `fview2` (all variants), CSV files from object detection have a new, more
  efficient format.

### Added

* In `fview2` (all variants), the maximum framerate for saving data to CSV files
  may be specified.

## 0.20.22 - 2019-02-24

### Changed

* In `fview2` (all variants, Pylon drivers), if a Pylon camera is already open,
  open a web browser to a guess of the correct URL. Disable with `--no-browser`.

## 0.20.21 - 2019-02-24

### Changed

* Substantial browser UI revision in `fview2` (all variants).

* `fview2-camtrig` will raise an error dialog in browser UI if contact
  to the camtrig USB device is lost.

* Default codec for MKV files is VP8 in `fview2` (all variants). This was a
  change from VP9 because there is seems to be a bug when saving to VP9 in which
  the encoded video is jerky.
