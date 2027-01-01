# Installation

## Software installation

Download releases from [our releases
page](https://github.com/strawlab/strand-braid/releases). The notes of each
release start with a **Downloads** table of the packages for each platform;
the same files are in the "Assets" section below the notes.

| Platform | Package | Status |
| :--- | :--- | :--- |
| Ubuntu Linux Long Term Support (LTS) releases and Debian 13 (Trixie) | `.deb` installer | Supported |
| Windows (x86_64) | portable `.zip` | **Experimental** |
| macOS (Apple Silicon) | portable `.zip` | **Experimental** |

Linux is the platform on which Strand Camera and Braid are mainly developed
and used. The rest of this guide describes the Linux installation unless it
says otherwise.

### Linux (Debian and Ubuntu)

Choose the installer for your distribution. The installers have names such as
`strand-braid-ubuntu-2404-<STRAND_BRAID_VERSION>.zip` and
`strand-braid-debian-trixie-<STRAND_BRAID_VERSION>.zip`. Download and expand the
appropriate `.zip` file. It contains a `README.txt` file with further
instructions and a `.deb` file which can be installed by double-clicking in the
file manager.

To use Basler cameras, also [install Pylon](#installing-pylon-basler-cameras).

### Windows and macOS (experimental)

> **The Windows and macOS packages are experimental.** They are new and much
> less tested than the Linux packages. Expect rough edges, and please report
> what you find at <https://github.com/strawlab/strand-braid/issues>.

The packages are named
`strand-braid-windows-x86_64-<STRAND_BRAID_VERSION>.zip` and
`strand-braid-macos-aarch64-<STRAND_BRAID_VERSION>.zip`. The macOS package is
for Apple Silicon (M1 and newer) and does not run on Intel Macs.

There is no installer. Each `.zip` is a folder of the programs, which run where
they are:

1. Download and expand the `.zip` to a location of your choice.
2. Keep the files of the folder together. `braid-run` starts the `strand-cam`
   which is in the same folder, and `strand-cam` loads the Basler Pylon shim
   from there.
3. Read the `README.txt` in the folder. It lists the camera backends available
   on that platform and what each needs to have installed.
4. Run the programs from a terminal (PowerShell or the Command Prompt on
   Windows, Terminal on macOS), by their full path or after adding the folder
   to your `PATH`.

Differences from the Linux installation:

- The programs are not code-signed. On macOS, downloaded programs are blocked
  until the quarantine mark is removed from the folder, once, with the command
  given in the `README.txt`. Windows may warn before it runs a program it does
  not recognize.
- Nothing is added to the application menu, and `.braidz` files are not
  associated with the viewer. Start `strand-cam-flydratrax` and
  `rerun-braidz-viewer` from a terminal.
- Serial devices have other names. Where this guide gives `/dev/ttyACM0` for
  the [LED box](./led_box.md) or the trigger box, use the port your system
  gives the device (on Windows `COM3`, `COM4`, …).

### Installing Rerun

Strand-Braid 1.0.0 includes a launcher and an importer. For live visualization
and opening `.braidz` files in Rerun, download the viewer from the **Assets**
section of the [Rerun 0.47.0 GitHub release](https://github.com/rerun-io/rerun/releases/tag/0.47.0).

| Platform | Download | Rename to |
| :--- | :--- | :--- |
| Linux (x86_64) | `rerun-cli-0.47.0-x86_64-unknown-linux-gnu` | `rerun` |
| macOS (Apple Silicon) | `rerun-cli-0.47.0-aarch64-apple-darwin` | `rerun` |
| Windows (x86_64) | `rerun-cli-0.47.0-x86_64-pc-windows-msvc.exe` | `rerun.exe` |

On Linux and macOS, run `chmod +x rerun` in the folder containing the renamed
file. On all platforms, put the executable in a folder on your `PATH` and
run `rerun --version` to check that it reports 0.47.0. For the Linux desktop
entry, `rerun` must also be on the desktop session's `PATH`.

You can [export an RRD or use the web viewer](./braidz-files.md#viewer)
without installing Rerun.

### Checking a download

Beside each `.zip` on the releases page is a checksum file of the same name
with `.sha256` added. To check that a download is complete and unaltered,
download both into one folder and run there:

```ignore
sha256sum -c strand-braid-ubuntu-2404-<STRAND_BRAID_VERSION>.zip.sha256
```

This prints the name of the `.zip` followed by `OK`. On macOS the command is
`shasum -a 256 -c` followed by the name of the checksum file. On Windows, in
PowerShell, print the checksum of the `.zip` and compare it by eye with the one
in the checksum file:

```ignore
Get-FileHash strand-braid-windows-x86_64-<STRAND_BRAID_VERSION>.zip -Algorithm SHA256
Get-Content strand-braid-windows-x86_64-<STRAND_BRAID_VERSION>.zip.sha256
```

Releases up to and including `1.0.0-rc.6` have no checksum files.

<!--

Note: the sources for the README.txt files included in the .zip files are
_packaging/deb-installer-zip-readme.txt,
_packaging/windows-installer-zip-readme.txt and
_packaging/macos-installer-zip-readme.txt. The checksum files are written by
_packaging/write-sha256.sh. The platform table above should agree with the
"Platform status" table in docs/developer-docs/making-releases.md and with the
labels in _packaging/update-release-downloads.sh.

-->

## Starting Strand Camera

<!--

Keep this section in sync with the packaging: the binaries and .desktop files
listed in _packaging/strand-braid/debian/strand-braid.install, the features
they are built with in .github/actions/package-strand-braid-deb/action.yml, and
the LED box startup behavior in strand-cam/src/led_box_task.rs.

-->

The `.deb` installs two builds of Strand Camera, and the Windows and macOS
`.zip` packages hold the same two. Both are the same program compiled with
different options; they share the same command-line arguments (run either with
`--help` to list them) and the same browser interface.

| Program | Start it from | Extra features |
| :--- | :--- | :--- |
| `strand-cam` | a terminal | — |
| `strand-cam-flydratrax` | a terminal, or the **Strand Camera (flydratrax)** entry in the desktop application menu | single-camera 2D Kalman tracking, *Online LED triggering*, a small native window |

Both builds include point (object) detection, checkerboard calibration and
AprilTag detection, and both can drive the [LED box](./led_box.md) manually
when given `--led-box <PORT>`. Both support the Basler (`--camera-backend
pylon`, the default), Allied Vision (`--camera-backend vimba`) and webcam
(`--camera-backend webcam`) backends.

### `strand-cam`

`strand-cam` has no entry in the application menu. Start it from a terminal:

```ignore
strand-cam
```

It opens the first camera it finds (choose another with `--camera-name`; list
them with `--list-cameras`) and opens the browser interface automatically. This
is also the program Braid starts for each of its cameras.

### `strand-cam-flydratrax`

`strand-cam-flydratrax` adds live single-camera 2D tracking (the *Kalman
tracking* section of the browser interface) and *Online LED triggering*, which
switches the LED box automatically from the tracked position of the animal. In
addition to the browser interface, it opens a small native window showing the
browser interface URL, a preview image and a **Quit** button.

The **Strand Camera (flydratrax)** application menu entry runs exactly this
command:

```ignore
strand-cam-flydratrax --led-box /dev/ttyACM0
```

> **The menu entry only works if an LED box is connected as `/dev/ttyACM0`.**
> If `/dev/ttyACM0` does not exist, cannot be opened (your user needs to be in
> the `dialout` group; see [Trigger box](#trigger-box)), or is a different
> device that does not answer with the LED box protocol version (for example a
> Raspberry Pi Pico Triggerbox, which also appears as `/dev/ttyACM*`), Strand
> Camera stops. Its window then shows "Strand Camera stopped with an error"
> and the reason, such as `Failed opening LED box "/dev/ttyACM0"` or `Timeout
> connecting to LED Box`, in place of the URL. Click **Quit**. The error is
> also recorded in the log file `~/.strand-cam-<DATE>_<TIME>...log` in your
> home directory.

To use `strand-cam-flydratrax` without an LED box, or with an LED box on a
different port, start it from a terminal instead:

```ignore
strand-cam-flydratrax
strand-cam-flydratrax --led-box /dev/ttyACM1
```

## Installing Pylon (Basler cameras)

To use Basler cameras (the `--camera-backend pylon` backend, which is the
default), install Basler's **Pylon 26.11.2**. Download it for your system from
the [Basler website](https://www.baslerweb.com/en/sales-support/downloads/software-downloads/).
On Debian and Ubuntu, take the Debian package for x86_64, which installs Pylon
in `/opt/pylon`.

Pylon is not part of the Strand Camera packages. They contain only a small
library, the *shim*, which works with this one Pylon version (see the next
section). Cameras of other vendors do not need Pylon.

If Pylon is not installed, `strand-cam` stops when it lists the cameras, with
an error which starts:

```text
Error: Could not load the shim library for Basler cameras. It needs Basler Pylon 26.11.2, which is probably not installed.
```

## Selecting or upgrading the Pylon version (Basler cameras)

Strand Camera and Braid talk to Basler cameras through a small *shim* library
(`libpylon-cabi`) that is loaded at runtime. The shim is what links against
Basler's proprietary Pylon SDK; the Strand Camera and Braid programs themselves
do not. This means you can change the Pylon version **without reinstalling or
rebuilding** Strand Camera or Braid — you only swap the shim and the matching
Pylon runtime.

The `.deb` package bundles a default shim built against Pylon
`26.11.2`. The versioned shim is installed under `/usr/lib/strand-braid/`,
with a `libpylon-cabi.so.2` symlink in `/usr/lib` so the dynamic loader finds it
automatically — no environment variable or other configuration is needed. For
most users this is all you need, and you can skip the rest of this section.

The portable Windows and macOS `.zip` packages bundle their shim in the same
folder as `strand-cam`, which finds it there automatically:

| Package | Bundled shim | Built against Pylon |
|---|---|---|
| Linux `.deb` | `libpylon-cabi-v2-linux-x86_64-pylon_26.11.2.so` | `26.11.2` |
| Windows `.zip` | `pylon-cabi-v2-windows-x86_64-pylon_26.11.2.dll` | `26.11.2` |
| macOS `.zip` | `libpylon-cabi-v2-macos-universal-pylon_26.11.2.dylib` | `26.11.2` |

### Using a different Pylon version

To run against a different Pylon version, you need two matching pieces:

1. **The Pylon runtime**, installed from Basler (for example into `/opt/pylon`).
   On Linux, install the Basler `.deb` for the version you want as described
   under [Installing Pylon](#installing-pylon-basler-cameras), just with the
   version of your choice. On Windows and macOS, use Basler's installer for that version.
2. **A shim built against that same Pylon version.** Pre-compiled shims are
   published at
   <https://strawlab.org/assets/libpylon-cabi/precompiled/>, with names like
   `libpylon-cabi-v2-linux-x86_64-pylon_<VERSION>.so` (on Windows,
   `pylon-cabi-v2-windows-x86_64-pylon_<VERSION>.dll`, without the `lib`
   prefix). Download the one for your platform whose `<VERSION>` matches the
   Pylon runtime you installed. (The shim can also be
   built from source from the
   [`pylon-shimload`](https://crates.io/crates/pylon-shimload) project if a
   pre-built one is not available.)

> **The shim and the Pylon runtime must be a matched pair.** A shim built for
> Pylon `X` requires the Pylon `X` runtime to be installed and discoverable at
> runtime; otherwise loading fails. Always install the two together.

> **The `v2` in the shim filename is the shim ABI generation**, not the Pylon
> version. The Strand Camera / Braid release you have installed expects a
> specific shim ABI generation (currently `v2`). Use a shim with the matching
> ABI generation; a mismatch is reported with a clear error at startup.

Once you have downloaded the shim, point `PYLON_CABI` at it. `PYLON_CABI` is
checked before falling back to the bundled shim, so your value always takes
precedence. The most direct way is to set it on the command line
for a single run:

```ignore
PYLON_CABI=/path/to/libpylon-cabi-v2-linux-x86_64-pylon_<VERSION>.so strand-cam --camera-backend pylon
```

To make the change persistent for your shell, export it from your shell startup
file (for example `~/.bashrc`):

```ignore
export PYLON_CABI=/path/to/libpylon-cabi-v2-linux-x86_64-pylon_<VERSION>.so
```

On Windows, set it in PowerShell for the current session:

```ignore
$env:PYLON_CABI = "C:\path\to\pylon-cabi-v2-windows-x86_64-pylon_<VERSION>.dll"
```

or persistently under "Edit environment variables for your account".

On Windows, Pylon must be in the folder that its installer suggests, for example
`C:\Program Files\Basler\pylon`, because the `PATH` is not searched for it. If it
is in another folder, copy the shim into the `Runtime\x64` folder of Pylon and set
`PYLON_CABI` to the full path of this copy.

`PYLON_CABI` is read from the process environment, so make sure it is set
wherever the software is launched — including non-interactive contexts such as a
`systemd` service, a `cron` job, or `sudo` without `-E`.

## Installing the Vimba SDK (Allied Vision cameras)

To use Allied Vision cameras (the `--camera-backend vimba` backend), install
Allied Vision's **Vimba X** SDK. Download `VimbaX_Setup-2024-1-Linux64.tar.gz`
from the [Allied Vision website](https://www.alliedvision.com/en/products/vimba-sdk/)
and follow Allied Vision's installation instructions.

> **Important:** Follow the Vimba SDK's own installation steps to the end — in
> particular, **run its GenTL path installer**. Extracting the archive alone is
> not sufficient. After extracting to `/opt`, run:
>
> ```sh
> sudo /opt/VimbaX_2024-1/cti/Install_GenTL_Path.sh
> ```
>
> This installs `/etc/profile.d/VimbaX_GenTL_Path_64bit.sh`, which sets the
> `GENICAM_GENTL64_PATH` environment variable so the SDK can find its GenTL
> *transport layers* (the `.cti` files under `/opt/VimbaX_2024-1/cti/`). Then
> **start a new login shell** (log out and back in, or open a new terminal) so
> that variable is in effect.
>
> If `GENICAM_GENTL64_PATH` does not point to the Vimba transport layers, Strand
> Camera fails to start the Vimba backend with the error `VmbErrorNoTL` ("no
> transport layer"), even though the SDK library itself loaded successfully. If
> you see that error, complete the Vimba installation as above. To set the
> variable for just one shell without the installer, export it directly:
>
> ```sh
> export GENICAM_GENTL64_PATH="/opt/VimbaX_2024-1/cti:$GENICAM_GENTL64_PATH"
> ```
>
> (The SDK also ships `Set_GenTL_Path.sh` for this, but that script must be
> sourced from within its own directory to work correctly, so the explicit
> `export` above is more reliable. The installer is the persistent fix.)

## Hardware installation

### Cameras

Currently Basler cameras are best supported. We use Basler's Pylon library to
access the cameras.

Allied Vision cameras using the Vimba X library are supported in Strand Camera
and Braid.

Consumer webcams (UVC and similar) are also supported through the `webcam`
camera backend, intended as a development convenience for running Strand Camera
without machine-vision hardware. Select it with `strand-cam --camera-backend
webcam`. See [Webcams](./hardware-selection.html#webcams) for capabilities and
limitations.

### Trigger box

Braid uses the [Straw Lab Triggerbox](https://github.com/strawlab/triggerbox)
hardware to synchronize the cameras. Two hardware variants are supported: one
based on an Arduino Nano and one based on a
[Raspberry Pi Pico](https://github.com/strawlab/triggerbox/tree/main/hardware_v3/braid-triggerbox-firmware-pico).

> **Note:** Cameras that support
> [PTP (Precision Time Protocol, IEEE 1588)](https://en.wikipedia.org/wiki/Precision_Time_Protocol)
> can synchronize themselves over the network without any additional hardware,
> making the Triggerbox unnecessary. However, PTP is not the best choice in
> every situation, so Triggerbox support remains available.

On Ubuntu, it is important to add your user to the `dialout` group so that you
can access the Triggerbox. Do so like this:

```ignore
sudo adduser <username> dialout
```

### Trigger cables

Each camera must be wired to receive the hardware trigger signal from the
Triggerbox. The Triggerbox outputs a voltage pulse on each trigger event; this
signal must be connected to the appropriate trigger input pin on every camera.

**Which pin to use depends on the camera model.** Strand Camera hard-codes the
trigger input line for each supported camera backend:

- **Allied Vision cameras (Vimba X backend):** `Line0` is used as the trigger
  source. Consult your camera's datasheet to identify which physical connector
  pin corresponds to `Line0` on your specific model.
- **Basler cameras (Pylon backend):** No trigger source line is explicitly
  overridden by Strand Camera; the camera's current `TriggerSource` setting is
  used. On most Basler cameras this defaults to `Line1`, which is typically the
  opto-isolated hardware trigger input on the multi-function I/O connector.
  Consult your camera's datasheet to confirm the correct pin.

**Building the cables.** Because camera I/O connectors vary by manufacturer and
model (Basler cameras commonly use a Hirose HR10 series connector; Allied Vision
cameras vary by model), you will generally need to build or order custom cables.
Each cable connects the Triggerbox trigger output to the appropriate trigger
input pin on a single camera, along with a common ground reference. Consult the
Triggerbox documentation and your camera's datasheet for the required voltage
and connector pinouts before building cables.
