# Strand Camera and Braid for Windows (x86_64)

This zip contains portable Windows (64-bit) builds of the Strand Camera
(https://strawlab.org/strand-cam/) and Braid (https://strawlab.org/braid/)
software, plus the related command-line tools. There is no installer: the
programs are self-contained `.exe` files that run in place.

## Experimental

This package is experimental: it is new and much less tested than the Linux
packages. Linux is the platform on which this software is mainly developed and
used.
Please report problems at https://github.com/strawlab/strand-braid/issues .

## Contents

* `strand-cam.exe`            - single-camera acquisition and tracking
* `strand-cam-flydratrax.exe` - strand-cam with the flydratrax online tracker
* `braid.exe` / `braid-run.exe` - multi-camera 3D acquisition and tracking
* various analysis and calibration tools (braidz-cli, braid-process-video,
  flytrax-csv-to-braidz, braid-april-cal-cli, strand-convert, ...)
* `pylon-cabi-*.dll`          - the Basler/Pylon C-ABI shim (see below)
* `licenses\`                 - third-party license notices, and
                                `PYLON-SHIM-NOTICE.txt` about the Pylon shim

## Setup

Unzip this folder to a location of your choice (for example
`C:\strand-braid`) and keep its files together: `braid-run.exe` starts the
`strand-cam.exe` which is in the same folder, and `strand-cam.exe` loads the
Pylon shim from there. So that you can invoke the tools by name, add that folder
to your `PATH`, or run the programs by their full path.

A symbolic link to a program, placed in another folder, works too: the program
then also looks in the folder of the file the link points to.

## Running

For optional Rerun visualization, download the rerun-cli binary from
https://github.com/rerun-io/rerun/releases/tag/0.47.0
and install it as `rerun.exe` on your PATH. See the installation instructions at
https://strawlab.github.io/strand-braid/installation.html#installing-rerun

Everything is run from the Windows command line -- open PowerShell or the
Command Prompt (`cmd.exe`) in the unzipped folder and run, for example:

    strand-cam.exe --camera-backend webcam

A single `strand-cam.exe` supports every camera backend; choose it with the
`--camera-backend` argument (`pylon`, `vimba`, `webcam`, or `sim`). The
webcam, vimba, and sim backends work out of the box. The Basler/Pylon backend
additionally requires the Pylon runtime and the Pylon C-ABI shim (see below).

Braid is run the same way as on Linux; it launches one `strand-cam.exe`
subprocess per camera:

    braid-run.exe run my-config.toml

## Camera driver prerequisites

### Webcams (UVC etc.) -- no prerequisites

The `webcam` backend uses the operating system's native capture interface
(Media Foundation on Windows) via the bundled code and needs no extra install.
It is intended as a development convenience and does not support hardware
triggering, so it is not suitable for synchronized multi-camera 3D tracking.

    strand-cam.exe --camera-backend webcam

### Vimba (Allied Vision cameras)

Install the Allied Vision Vimba X SDK for Windows from
https://www.alliedvision.com/en/products/vimba-sdk/ . The Vimba backend loads
`VmbC.dll` at runtime from the default install location
(`C:\Program Files\Allied Vision\Vimba X\bin\VmbC.dll`).

    strand-cam.exe --camera-backend vimba

### Pylon (Basler cameras)

Install the Basler Pylon runtime for Windows from
https://www.baslerweb.com/en/sales-support/downloads/software-downloads/ .

The Pylon backend loads a small public "Pylon C-ABI shim" DLL at runtime. The
shim bundled in this folder next to `strand-cam.exe`
(`pylon-cabi-v2-windows-x86_64-pylon_26.11.2.dll`) was built for Pylon
26.11.2 and is used automatically, so install that Pylon version. The shim
also needs the Microsoft Visual C++ Redistributable (x64). (The programs in this
zip do not need it themselves, so the other backends work without it.)

Pylon itself is not part of this package, and Basler AG neither supports this
software nor accepts liability for it: see `licenses\PYLON-SHIM-NOTICE.txt`.

Keep the installation folder that the Pylon installer suggests
(`C:\Program Files\Basler\pylon`). `strand-cam.exe` does not search the `PATH`
for Pylon. If Pylon is in another folder, copy the shim into its `Runtime\x64`
folder and set the `PYLON_CABI` environment variable to the full path of this
copy.

To use a different Pylon version, install the matching Pylon runtime and set the
`PYLON_CABI` environment variable to the full path of a shim DLL built for it.
See "Selecting or upgrading the Pylon version" in the User Guide:
https://strawlab.github.io/strand-braid/installation.html

If the Pylon runtime is not installed, the other backends (webcam, vimba, sim)
still work normally -- only `--camera-backend pylon` requires it.
