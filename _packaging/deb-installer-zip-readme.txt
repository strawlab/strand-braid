# Strand Camera and Braid .deb installer

The .deb file here installs the Strand Camera (https://strawlab.org/strand-cam/)
and Braid (https://strawlab.org/braid/) software packages.

## Prerequisites

### Pylon (Basler cameras)

To use Basler cameras, you must first install Basler's Pylon 26.11.2. Download its
Debian package for x86_64 from
https://www.baslerweb.com/en/sales-support/downloads/software-downloads/

This .deb bundles a Pylon shim built for Pylon 26.11.2 (installed under
/usr/lib/strand-braid/) and selects it automatically. To run against a different
Pylon version, install the matching Pylon runtime and a matching shim and set
the PYLON_CABI environment variable. See "Selecting or upgrading the Pylon
version" in the User Guide:
https://strawlab.github.io/strand-braid/installation.html

Pylon itself is not part of this package, and Basler AG neither supports this
software nor accepts liability for it: see licenses/PYLON-SHIM-NOTICE.txt
(installed as /usr/share/doc/strand-braid/licenses/PYLON-SHIM-NOTICE.txt).

### Vimba (Allied Vision Technology cameras)

To use Allied Vision Technology (AVT) cameras making use of AVT's Vimba drivers,
you must install `VimbaX_Setup-2024-1-Linux64.tar.gz`. Download from
https://www.alliedvision.com/en/products/vimba-sdk/. Install like this:

    sudo tar xzf VimbaX_Setup-2024-1-Linux64.tar.gz -C /opt

This will install the following file, among others: `/opt/VimbaX_2024-1/bin/libVmbC.so`.

Then complete the Vimba installation by running its GenTL path installer, which
sets up the GENICAM_GENTL64_PATH environment variable so the SDK can find its
GenTL transport layers (the `.cti` files under `/opt/VimbaX_2024-1/cti/`):

    sudo /opt/VimbaX_2024-1/cti/Install_GenTL_Path.sh

Log out and back in (or open a new terminal) afterwards so the variable takes
effect. If you skip this step, the Vimba backend fails to start with the error
"VmbErrorNoTL" even though the library itself loaded successfully.

## Installation

You should be able to install the .deb file by double clicking on it in a file
navigator. Alternatively, you can install it from the command line:

    sudo apt install ./@STRAND_BRAID_DEB_FILENAME@

## Running

For optional Rerun visualization, download the rerun-cli binary from
https://github.com/rerun-io/rerun/releases/tag/0.47.0
and install it as `rerun` on your PATH. See the installation instructions at
https://strawlab.github.io/strand-braid/installation.html#installing-rerun

There are various ways to run Braid and Strand Camera. To get started, run
strand camera for your camera. A single `strand-cam` program supports both
camera vendors; choose the driver with the `--camera-backend` argument.

For Basler cameras, the Pylon driver is used (this is also the default when
`--camera-backend` is omitted):

    strand-cam --camera-backend pylon

For Allied Vision cameras, the Vimba driver is used:

    strand-cam --camera-backend vimba

A second build, `strand-cam-flydratrax`, adds live single-camera 2D tracking
and online LED triggering. It is also available as "Strand Camera (flydratrax)"
in the application menu. That menu entry runs
`strand-cam-flydratrax --led-box /dev/ttyACM0` and fails to start unless an
LED box is connected there; without an LED box, run `strand-cam-flydratrax`
from a terminal instead. See "Starting Strand Camera" in the User Guide:
https://strawlab.github.io/strand-braid/installation.html#starting-strand-camera
