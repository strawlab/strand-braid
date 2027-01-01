# `.braidz` files

A `.braidz` file contains the results of realtime tracking, the tracking
parameters, and so on. By default, Braid saves `.braidz` files to
`~/BRAID-DATA/`. Each filename encodes the date and time recording began
(e.g. `20240315_143022.braidz`).

## Viewer

A viewer for `.braidz` files is at [braidz.strawlab.org](https://braidz.strawlab.org/).

## Visualizing with Rerun

[Rerun](https://rerun.io/) can display a `.braidz` file as an interactive 3D
reconstruction alongside the 2D detections from each camera.
After [installing Rerun](./installation.md#installing-rerun), run

```sh
rerun-braidz-viewer recording.braidz
```

The launcher checks the viewer version and makes the accompanying
`rerun-importer-braidz` available to Rerun. Keep the two programs together.
If the importer is on your `PATH` when Rerun starts, you can also open a
`.braidz` file directly from Rerun. Check `braidz/diagnostics` in the viewer
for conversion warnings, including limitations of the camera model.

To save the visualization for later, export an `.rrd` file and open it with
`rerun`:

```sh
braidz-export-rrd <recording.braidz>
rerun <recording.braidz>.rrd
```

To specify a different output path, use `--output`:

```sh
braidz-export-rrd <recording.braidz> --output <output.rrd>
rerun <output.rrd>
```

If you recorded MP4 videos at the same time, pass them as additional positional
arguments to embed camera video frames in the viewer:

```sh
braidz-export-rrd <recording.braidz> <camera1.mp4> <camera2.mp4> --output <output.rrd>
rerun <output.rrd>
```

Omitting the video files produces a smaller `.rrd` much faster.

The Rerun viewer shows the 3D trajectory of each tracked object alongside 2D
detections for each camera. Each camera view displays two markers per detected
object: the raw 2D detection from Strand Camera and the reprojection of Braid's
3D estimate into that camera's image plane.

## Offline retracking

Braid prioritises low latency during live operation: if 2D detections arrive
out of order (e.g. delayed by the network), those late detections are discarded
rather than held for later processing. All detections are still written to the
`.braidz` file, however, so it is possible to reprocess the data offline and
recover 3D estimates that were missed during live tracking.

Use `braid-offline-retrack` to retrack a `.braidz` file with all available
data:

```sh
braid-offline-retrack --data-src <input.braidz> --output <retracked.braidz>
```

The output file uses the same calibration and tracking parameters as the
original recording. You can override either or both:

```sh
braid-offline-retrack \
  --data-src <input.braidz> \
  --output <retracked.braidz> \
  --tracking-params <params.toml> \
  --new-calibration <calibration.xml>
```

`--tracking-params` accepts a TOML file containing
[`TrackingParams`](https://strawlab.org/strand-braid-api-docs/latest/braid_types/struct.TrackingParams.html)
fields. `--new-calibration` accepts a Braid XML calibration file. Both are
optional and can be combined or used independently.

Retracking commonly improves results in these ways:

- 3D position estimates may be added or adjusted for frames where they were
  absent in the live recording.
- Trajectories that were assigned separate object IDs (due to brief tracking
  loss) may be unified into a single object.
- Low-confidence projections near periods of lost tracking may be reduced.

> **Warning:** Object IDs in the output file are renumbered starting from 0,
> regardless of the IDs in the original recording. Any downstream scripts that
> reference object IDs from the original `.braidz` file must be updated to use
> the new IDs.

Note: `braid-offline-retrack` will not overwrite an existing file, so the
output filename must differ from the input.

## Analysis scripts

Scripts to analyze your `.braidz` files can be found at [github.com/strawlab/strand-braid/tree/main/docs/user-docs/analysis](https://github.com/strawlab/strand-braid/tree/main/docs/user-docs/analysis).

### Latency Analysis

To analyze the latency of your setup with Braid, you can use the Jupyter Notebook `braid-latency-analysis.ipynb`.

### Content analysis

The Jupyter Notebook `braidz-contents.ipynb` can be used to view the Kalman estimates, the raw 2D detections, data on the association of cameras, and data on associations between 2D detection and 3D Tracking in your `.braidz` file.

## Plotting

The following plots were made with the file
[20201112_133722.braidz](https://strawlab-cdn.com/assets/20201112_133722.braidz).
The scripts can be accessed at
[github.com/strawlab/strand-braid/tree/main/docs/user-docs/analysis](https://github.com/strawlab/strand-braid/tree/main/docs/user-docs/analysis).
A Jupyter Notebook to create all of these plots can be found in `braid-plotting.ipynb` in the same folder.

### `braid-analysis-plot-data2d-timeseries.py`

![images/braid-analysis-plot-data2d-timeseries.png](images/braid-analysis-plot-data2d-timeseries.png)

### `braid-analysis-plot-kalman-estimates-timeseries.py`

![images/braid-analysis-plot-kalman-estimates-timeseries.png](images/braid-analysis-plot-kalman-estimates-timeseries.png)

### `braid-analysis-plot3d.py`

![images/braid-analysis-plot3d.png](images/braid-analysis-plot3d.png)

## File Format

A `.braidz` file is actually a ZIP file with specific contents. It can be
helpful to know about these specifics when problems arise.

For the on-disk schema versioning policy and history of changes across schema
versions, see
[`braidz-schema-versioning.md`](https://github.com/strawlab/strand-braid/blob/main/braid/braid-types/braidz-schema-versioning.md).

### Showing the contents of a `.braidz` file

You can show the filenames inside a .braidz file with
`unzip -l FILENAME.braidz`.

### Extracting a `.braidz` file

You can extract a `.braidz` file to its contents with `unzip FILENAME.braidz`.

### Creating a `.braidz` file

You can create a new `.braidz` file with:

```ignore
cd BRAID_DIR
zip ../FILENAME.braidz *
```

Note, your `.braidz` file should look like this - with no directories other than
`images/`.

```ignore
$ unzip -l 20191125_093257.braidz
Archive:  20191125_093257.braidz
zip-rs
  Length      Date    Time    Name
---------  ---------- -----   ----
       97  2019-11-25 09:33   README.md
      155  2019-11-25 09:33   braid_metadata.yml
        0  2019-11-25 09:33   images/
   308114  2019-11-25 09:33   images/Basler_22005677.png
   233516  2019-11-25 09:33   images/Basler_22139107.png
   283260  2019-11-25 09:33   images/Basler_22139109.png
   338040  2019-11-25 09:33   images/Basler_22139110.png
       78  2019-11-25 09:33   cam_info.csv.gz
     2469  2019-11-25 09:33   calibration.xml
      397  2019-11-25 09:33   textlog.csv.gz
   108136  2019-11-25 09:33   kalman_estimates.csv.gz
      192  2019-11-25 09:33   trigger_clock_info.csv.gz
       30  2019-11-25 09:33   experiment_info.csv.gz
     2966  2019-11-25 09:33   data_association.csv.gz
   138783  2019-11-25 09:33   data2d_distorted.csv.gz
---------                     -------
  1416233                     15 files
```

Note that the following is NOT a valid `.braidz` file because it has a leading
directory name for each entry.

```ignore
$ unzip -l 20191119_114103.NOT-A-VALID-BRAIDZ
Archive:  20191119_114103.NOT-A-VALID-BRAIDZ
  Length      Date    Time    Name
---------  ---------- -----   ----
        0  2019-11-19 11:41   20191119_114103.braid/
       97  2019-11-19 11:41   20191119_114103.braid/README.md
      155  2019-11-19 11:41   20191119_114103.braid/braid_metadata.yml
        0  2019-11-19 11:41   20191119_114103.braid/images/
   320906  2019-11-19 11:41   20191119_114103.braid/images/Basler_22005677.png
   268847  2019-11-19 11:41   20191119_114103.braid/images/Basler_22139107.png
   308281  2019-11-19 11:41   20191119_114103.braid/images/Basler_22139109.png
   346232  2019-11-19 11:41   20191119_114103.braid/images/Basler_22139110.png
   225153  2019-11-19 11:41   20191119_114103.braid/images/Basler_40019416.png
       86  2019-11-19 11:41   20191119_114103.braid/cam_info.csv.gz
     2469  2019-11-19 11:41   20191119_114103.braid/calibration.xml
       10  2019-11-19 11:41   20191119_114103.braid/textlog.csv.gz
       10  2019-11-19 11:41   20191119_114103.braid/kalman_estimates.csv.gz
       10  2019-11-19 11:41   20191119_114103.braid/trigger_clock_info.csv.gz
       10  2019-11-19 11:41   20191119_114103.braid/experiment_info.csv.gz
       10  2019-11-19 11:41   20191119_114103.braid/data_association.csv.gz
 20961850  2019-11-19 12:17   20191119_114103.braid/data2d_distorted.csv.gz
---------                     -------
 22434126                     17 files
```

### Contents of a `.braidz` file

The most important tables in the `.braidz` file are `kalman_estimates`, with the
3D tracking results, and `data2d_distorted`, with the 2D camera detections.

#### `braid_metadata.yml`

`original_recording_time` is when the recording started, as an RFC 3339 time
with the UTC offset of the recording computer, e.g.
`2026-06-25T17:16:03.339709124+02:00`. `original_recording_time_zone` is the
name of that computer's time zone in the IANA time zone database, e.g.
`Europe/Berlin`. The offset gives the local time of day at the start of the
recording. The name additionally gives it for the rest of the recording when
that runs through a change to or from daylight saving time, and says where the
offset is from.

`original_recording_time_zone` is absent if the recording computer could not
name its time zone, and in files saved by Braid 1.0.0-rc.6 and earlier. The
first line of `textlog.csv` in those older files has the name as
`time_tzname0`. The readers in this repository (e.g. `braidz-cli`) report that
name as `original_recording_time_zone` if the textlog was written at the
recording time and the time zone has the stored UTC offset at that time.

A file made from a recording, e.g. by retracking, has the recording time and
time zone of the original, in `braid_metadata.yml` and in the first line of
`textlog.csv`. Braid 1.0.0-rc.6 and earlier instead wrote the time of
retracking and the time zone of the retracking computer to the textlog. That
name is not used.

`saving_program_name`, `git_revision` and `saving_time` describe the writing of
the file, not the recording: which program wrote it, built from which revision
of the source code, and when (in UTC). In a recording, `saving_program_name` is
`braid` and `saving_time` is within moments of `original_recording_time`. A
file made later from a recording has the `original_recording_time` of that
recording, the name of the program which made it (e.g. `braid-offline-retrack`)
and the time at which it did. `saving_time` is absent in files saved by Braid
1.0.0-rc.6 and earlier.

#### `data2d_distorted` table

The `data2d_distorted` table contains the raw (2D) camera detections and is
typically quite large. See the documentation for the row type
[Data2dDistortedRow](https://strawlab.org/strand-braid-api-docs/latest/braid_types/struct.Data2dDistortedRow.html).
This file is important for carrying synchronization data between cameras. For
example, when saving videos, the timing data carried by the
[frame](https://strawlab.org/strand-braid-api-docs/latest/braid_types/struct.Data2dDistortedRow.html#structfield.frame)
and
[block_id](https://strawlab.org/strand-braid-api-docs/latest/braid_types/struct.Data2dDistortedRow.html#structfield.block_id)
fields is important.

The `timestamp` field is the trigger time in UTC, as seconds since 1970, while
`cam_received_timestamp` is when the computer received the frame, by its own
clock. With `PtpSync` triggering, `timestamp` is computed from the camera's
PTP time, `device_timestamp` (nanoseconds), by subtracting
`ptp_utc_offset_secs` from `braid_metadata.yml`. PTP time is not always UTC:
see [PTP time, UTC and TAI](https://strawlab.org/strand-braid-api-docs/latest/braid_types/struct.PtpSyncConfig.html#ptp-time-utc-and-tai).
Files from before this field existed took the offset as 0; if such a file was
recorded with a grandmaster that sends TAI, its `timestamp` values are about 37
seconds later than its `cam_received_timestamp` values, instead of a few
milliseconds earlier.

#### `kalman_estimates` table

The `kalman_estimates` tables contains the estimated state (positions and
velocities) of each tracked object in addition to the estimated covariance. See
the documentation for the row type
[KalmanEstimatesRow](https://strawlab.org/strand-braid-api-docs/latest/braid_types/struct.KalmanEstimatesRow.html).

#### `data_association` table

The `data_association` table contains which camera detections contributed to
estimating the state of which objects in the `kalman_estimates` table. See the
documentation for the row type
[DataAssocRow](https://strawlab.org/strand-braid-api-docs/latest/braid_types/struct.DataAssocRow.html).

### Chunked iteration of `kalman_estimates`

The primary tracking results are in the `kalman_estimates` table. There can
often be many gigabytes of data here, and thus it is useful to iterate over
duration-defined chunks in this file. This way, the entire `.braidz` file never
needs to be decompressed and the all results do not need to fit in your
computer's memory at once.

This following example uses the `pybraidz_chunked_iter` Python package. It
iterates over chunks of the file `20201104_174158.braidz`, which can be
downloaded [here](https://strawlab-cdn.com/assets/20201104_174158.braidz):

```python
import pybraidz_chunked_iter # install with "pip install pybraidz_chunked_iter"
import pandas as pd

# The filename of the braidz file
braidz_fname = "20201104_174158.braidz"

# Open the braidz file and create chunks of 60 second durations.
estimates_chunker = pybraidz_chunked_iter.chunk_on_duration(braidz_fname, 60)

# One could also create chunks with 100 frames of data.
# estimates_chunker = pybraidz_chunked_iter.chunk_on_num_frames(braidz_fname, 100)

# Iterate over each chunk
for chunk in estimates_chunker:
    print("Read chunk with %d rows"%(chunk["n_rows"],))

    # Create a pandas DataFrame with the data from each chunk
    df = pd.DataFrame(data=chunk["data"])
    print(df)
```
