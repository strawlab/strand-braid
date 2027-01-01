# Braid Configuration and Launching

## How to launch Braid

The central runtime of Braid, the `braid-run` executable, is launched from the
command line like so:

```ignore
braid run braid-config.toml
```

The `braid-config.toml` is the path of a Braid TOML configuration file.

### Opening the Braid browser interface

Braid is operated from a web browser. When it starts, Braid logs the addresses
at which its browser interface can be reached, each on a line beginning with
`Predicted URL:`. Copy one into a browser. An address which carries an access
token (`?token=...`) is followed by the time until which the token is valid;
a browser that has once opened the interface keeps a session and does not need
the token again.

On the computer running Braid itself, `http://127.0.0.1:<port>/` also works,
where `<port>` is the port of `http_api_server_addr` in the `[mainbrain]`
section of the configuration. Clients on this computer (loopback) are always
trusted, so no token is needed.

To open the interface on another device, such as a phone, click **Connect a
device 📱** in the browser interface. It shows a QR code for each address.
In 1.0.0-rc.6 and earlier, Braid printed the QR codes in the terminal.

## Braid TOML configuration files

The Braid configuration file, in the [TOML format](https://toml.io/), specifies
how Braid and multiple Strand Camera instances are launched. Any options not
specified result in default values being used. The defaults should be reasonable
and secure, allowing minimal configurations describing only specific aspects of
a particular setup.

The reference documentation for the `BraidConfig` type, which is automatically
deserialized from a `.toml` file:
[`braid_config_data::BraidConfig`](https://strawlab.org/strand-braid-api-docs/latest/braid_config_data/struct.BraidConfig.html).

Here is a minimal configuration for a 3 camera Braid setup:

```toml
{{#include ../../../../braid/simple.toml}}
```

Each camera `name` is computed from its vendor and serial number (for example
`Basler-22005677`). To discover the names of the connected cameras without
launching a camera, run:

```sh
strand-cam --list-cameras
```

This prints the available cameras (name, model, and serial) for the selected
`--camera-backend` (Basler Pylon by default) and exits. Use a printed name as
the `name` of a `[[cameras]]` entry above, or with `strand-cam --camera-name`.
For machine-readable output, add `--json`:

```sh
strand-cam --list-cameras --json
```

## Camera synchronization (the `[trigger]` table)

For 3D tracking, all cameras must expose frames that were acquired at the same
instant so that Braid can combine their 2D detections. How this synchronization
is achieved is configured in the optional `[trigger]` table. The variant is
selected with the `trigger_type` key. If the `[trigger]` table is omitted, Braid
defaults to `FakeSync` (see below), which is **not** true synchronization and is
intended only for testing.

The reference documentation is
[`braid_types::TriggerType`](https://strawlab.org/strand-braid-api-docs/latest/braid_types/enum.TriggerType.html).

### `PtpSync` — GigE cameras synchronized over the network with PTP

This is the recommended method for GigE Vision cameras (such as Basler GigE
models) that support the Precision Time Protocol (PTP, IEEE 1588). The cameras
discipline their clocks to a PTP master clock running on the host PC (for
example via [`ptpd`](https://github.com/ptpd/ptpd)), and Braid programs each
camera to emit frames on a shared periodic schedule.

```toml
[trigger]
trigger_type = "PtpSync"
# The frame period in microseconds. 25000 µs = 25 ms = 40 fps.
periodic_signal_period_usec = 25000.0
# How many seconds PTP time is ahead of UTC.
# 0 (the default) if the grandmaster sends UTC; see below.
# utc_offset_secs = 0
```

The **camera frame rate is set by `periodic_signal_period_usec`** — it is the
interval between triggers, in microseconds. For example `25000.0` gives 40 fps,
`20000.0` gives 50 fps, and `10000.0` gives 100 fps.

> **Warning:** Do not set the period shorter than the camera exposure time
> (configured in the camera's `.pfs`/settings). If the exposure is longer than
> the trigger period, the camera cannot produce a frame for every trigger, and
> the effective frame rate will differ from the configured value and cameras may
> desynchronize. Set the exposure time below the period (e.g. for 40 fps / 25 ms,
> use an exposure well under 25 ms).

**Set `utc_offset_secs` to fit what the grandmaster sends.** The cameras stamp
each frame with PTP time, which is the time of the grandmaster, and Braid
converts it to UTC for the `timestamp` columns of the `.braidz` file. PTP time
is not always UTC and not always TAI:

- If the grandmaster sends UTC, leave `utc_offset_secs` at its default, 0.
  `ptpd` with its preset `masteronly` sends UTC, and so does `ptp4l` with
  software time stamping.
- If the grandmaster sends TAI, set `utc_offset_secs = 37`. TAI has been 37
  seconds ahead of UTC since 2017, and a leap second would change this number.
  Hardware grandmasters normally send TAI, and so does `ptp4l` with hardware
  time stamping.

The reference for this is
[PTP time, UTC and TAI](https://strawlab.org/strand-braid-api-docs/latest/braid_types/struct.PtpSyncConfig.html#ptp-time-utc-and-tai)
in the API documentation. It also covers the names that IEEE 1588 uses, what
is saved in the files, recordings from older versions and leap seconds.

When it starts, each Strand Camera compares its camera's PTP time with the
computer's clock, and stops with an error naming the correct setting if
`utc_offset_secs` does not match (see
[Troubleshooting](./troubleshooting.md#ptp-synchronization-problems)). To see
what a grandmaster announces, run the following (`pmc` is part of
linuxptp) on a computer on the camera network, replacing `eth0` with its
interface there:

```sh
sudo pmc -4 -i eth0 -b 1 'GET TIME_PROPERTIES_DATA_SET'
```

In the reply, `ptpTimescale 1` means that the grandmaster announces TAI.
`ptpTimescale 0` means that it starts counting where it chooses; with `ptpd` and
`ptp4l` this normally means UTC. What a grandmaster announces is not always
what it sends, and the check at startup measures what it sends. The offset
used is saved as
`ptp_utc_offset_secs` in the `braid_metadata.yml` of each recording.

Setting up `ptpd` and the network (jumbo frames, the correct interface, the host
as PTP master) is an operating-system task performed once; see the
[Troubleshooting](./troubleshooting.md#ptp-synchronization-problems) page if
cameras fail to synchronize.

### `TriggerboxV1` — hardware trigger over USB

Cameras are triggered by a hardware pulse from a [Straw Lab
triggerbox](https://github.com/strawlab/triggerbox). This works with cameras
that have an external trigger input (including USB cameras) and provides
sub-millisecond timing.

```toml
[trigger]
trigger_type = "TriggerboxV1"
device_fname = "/dev/trig1"   # serial device of the triggerbox
framerate = 100.0             # frames per second
```

### `DeviceTimestamp` — rely on camera-provided timestamps

Cameras are synchronized using timestamps reported by the cameras themselves
(for example, cameras already disciplined to a common clock by external means).

```toml
[trigger]
trigger_type = "DeviceTimestamp"
```

### `FakeSync` — no real synchronization (testing only)

Braid pretends the cameras are synchronized at a fixed nominal frame rate. This
is useful for development and with emulated cameras, but must **not** be used for
real 3D tracking, because frames from different cameras are not actually
simultaneous. The Braid GUI displays a warning when `FakeSync` is in effect.

```toml
[trigger]
trigger_type = "FakeSync"
framerate = 95.0
```

## Inspecting the resolved configuration

To see the full configuration that Braid will use — including all default
values filled in for options not present in your `.toml` file — run:

```sh
braid-show-config <config.toml>
```

This prints the complete resolved configuration to stdout without launching
Braid. It is useful for verifying settings before a recording session and for
understanding what defaults are in effect.
