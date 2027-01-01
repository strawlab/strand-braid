# Troubleshooting

## Synchronization problems

Braid uses the [Straw Lab Triggerbox](https://github.com/strawlab/triggerbox)
to send a hardware trigger signal to all cameras simultaneously. If cameras are
not synchronized, check the following:

**Permission to access the Triggerbox serial port.** On Ubuntu, the Triggerbox
appears as a serial device (e.g. `/dev/ttyUSB0`). Your user must be in the
`dialout` group to access it:

```ignore
sudo adduser <username> dialout
```

After adding yourself to the group, log out and back in for the change to take
effect. You can verify group membership with the `groups` command.

**Triggerbox connected and detected.** Confirm the Triggerbox is plugged in and
that the device file appears under `/dev/ttyUSB*` or `/dev/ttyACM*`. The Braid
log output at startup will indicate whether the Triggerbox was found.

**Trigger cables.** Each camera must be connected to the Triggerbox with a
trigger cable. Verify that every cable is seated properly at both ends.

**Frame rate consistency.** Ensure that every camera is configured to the same
frame rate. Mismatched frame rates will cause synchronization failures even when
the hardware trigger is working correctly.

## PTP synchronization problems

When using GigE cameras synchronized over a network via PTP (Precision Time
Protocol), synchronization failures typically appear in the Braid log as
repeated warnings such as:

```text
launch time precedes device timestamp. Is time running backwards?
```

or as Braid reporting that cameras are not synchronizing.

**PTP daemon not running or misconfigured.** The PTP daemon (e.g. `ptpd`) must
be running with the host PC set as the PTP master clock. Check its status with:

```sh
systemctl status ptpd
```

A healthy output will include a `Started ptpd.service` log entry. If not, check
that the daemon is configured correctly (the `ptpengine:preset=masteronly` and
correct `ptpengine:interface` settings) and restart it:

```sh
systemctl restart ptpd
```

**Wrong network interface.** The PTP daemon must be bound to the same network
interface that the cameras are connected to. Use `ip link | grep "state UP"` to
identify the correct interface name and confirm it matches the
`ptpengine:interface` setting in your PTP configuration file.

**Jumbo frames not enabled.** GigE cameras typically require jumbo frames (MTU
9000) on both the PC network interface and the switch. Verify the MTU is set to
9000 on the PC's network connection and that jumbo frames are enabled in the
switch settings.

**Strand Camera stops with "PTP time is N seconds ahead of this computer's
clock".** Braid converts the cameras' PTP time to UTC using `utc_offset_secs`
in the `[trigger]` section of the Braid configuration (see
[PtpSync](./braid_configuration_and_launching.md#ptpsync--gige-cameras-synchronized-over-the-network-with-ptp)),
and each camera checks this at startup. Because a camera which has just been
powered on can take some seconds to follow the grandmaster, Strand Camera first
waits up to 60 seconds for the mismatch to go away, logging "waiting 1 second
in case the camera has not yet synchronized to the grandmaster", and stops only
if it persists.

- About 37 seconds ahead: the grandmaster sends TAI. Set `utc_offset_secs` to
  the whole number of seconds the error names: 37, which TAI has been ahead of
  UTC since 2017, unless a leap second has changed it since.
- About 0 seconds ahead: the grandmaster sends UTC. Set `utc_offset_secs = 0`,
  or remove it.
- Anything else: the grandmaster sends neither. Usually the PTP daemon is not
  running and one of the cameras has become grandmaster, counting from when it
  was powered on; check the daemon as described above. Otherwise, check that
  this computer's clock is synchronized (`timedatectl`).

The reference for PTP time in Braid is
[PTP time, UTC and TAI](https://strawlab.org/strand-braid-api-docs/latest/braid_types/struct.PtpSyncConfig.html#ptp-time-utc-and-tai).

**Camera clocks drifting on first launch.** On the first launch after cameras
have been powered on it can take several seconds for PTP to bring all camera
clocks into agreement. The "Is time running backwards?" warning will stop
appearing once synchronization is established. If it persists for more than
30 seconds, check the items above.

## AprilTag detection drops frames during calibration

AprilTag detection is computationally intensive. If you see frame-drop errors
while recording AprilTag detections for calibration, try one of the following:

- Run Strand Camera as a standalone instance (not via Braid) for the calibration step.
- Reduce the camera frame rate to around 10 FPS for this step only.

## Remote cameras fail to connect: "Connection refused" on `0.0.0.0`

If Braid shows an error like the following when remote cameras (on a separate
computer) try to connect:

```text
Internal server error: hyper-util error `client error (Connect)`
BuiBackendSessionError { source: HyperUtil(...Connect, ConnectError("tcp connect error",
0.0.0.0:PORT, Os { code: 111, kind: ConnectionRefused ... })) }
```

This means Braid cannot connect back to the Strand Camera HTTP server on the
remote machine. The address `0.0.0.0:PORT` is not a routable destination from a
different computer.

**Common causes and fixes:**

1. **Old version of Strand Camera**: Versions before 1.0.0-rc.2 did not
   automatically detect the correct local IP. Upgrade to the current release.

2. **Using an explicit `--braid-url` in shell scripts that differs from the URL
   Braid prints on startup**: Use the URL that Braid prints at startup. Braid
   also prints the suggested `strand-cam` command line for each remote
   camera.

3. **Network path does not exist**: Ensure there is a network route from the
   Braid machine to the remote camera computer and back. Check firewall rules on
   both machines.

4. **Manual override needed**: If auto-discovery fails, set the
   `http_server_addr` in the camera's `[[cameras]]` config entry in the braid
   toml configuration to the specific IP of the camera machine:

   ```toml
   [[cameras]]
   name = "Camera-1"
   start_backend = "remote"
   http_server_addr = "192.168.1.20:0"  # IP of the remote camera machine
   ```

See [Remote Cameras for Braid](braid_remote_cameras.md) for the full setup guide.

## Camera fails to open: "controlled by another application"

If launching Strand Camera or Braid fails with an error mentioning that opening
the camera failed and that *"The device is controlled by another application"*,
the camera is already open in another program. The camera vendor SDKs (Basler
Pylon, Allied Vision Vimba) allow only **one** application to open a given camera
at a time.

The most common causes are:

- **Basler Pylon Viewer** (or the pylon IP Configurator) is open with the camera
  selected. Close it fully — it is good practice to close vendor viewers before
  starting Braid.
- **A previous Braid or Strand Camera instance is still running.** A browser GUI
  window can be closed while the program keeps running in its terminal. Find the
  terminal still running the program and stop it (Ctrl+C), or otherwise ensure no
  stale `strand-cam` / `braid-run` process is holding the camera.

Once the other application has released the camera, start Braid again.

## Any other problem or question

To help diagnose issues, it is helpful to increase logging verbosity by setting
the `RUST_LOG` environment variable to `debug` (or, more verbose, `trace`) when
running Braid or Strand Camera. For example:

```sh
RUST_LOG=debug braid run braid-config.toml
```

```sh
RUST_LOG=debug strand-cam
```

Please [report any issues you
face](https://github.com/strawlab/strand-braid/issues) or [ask any questions you
may have](https://groups.google.com/forum/#!forum/multicams).
