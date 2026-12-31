# Live-tracking latency measurement

Measures the end-to-end latency of Braid's live 3D tracking with the braid-sim
image-level path (real feature detector, real UDP transport, real mainbrain —
no camera hardware), and analyzes where any latency tail originates.

## Running

```bash
braid/braid-sim/latency/run-latency-baseline.sh [sim.toml] [out-dir]
```

Defaults: `../example-sim-multi.toml` (5 cameras, 2 insects, 100 fps), a
release build (built automatically unless `STRAND_BRAID_TARGET_DIR` is set),
and a 125 s recording (`RECORD_SECONDS`). Requires
[`uv`](https://docs.astral.sh/uv/) for the Python helpers. Always measure on
release builds.

While it records, the run also changes the exposure time of every camera
(`SETTINGS_RATE_HZ` times per second and camera, default 5; `0` leaves the
cameras alone), the way a person does with the slider in the browser. Nothing
else in a simulated run reaches for a camera while it acquires, so without
this a camera whose settings cannot be reached during acquisition goes
unnoticed.

The run fails, with a non-zero exit status, if

- a setting change is not reported back by the camera within 5 s,
- fewer than 99% of the recorded frames have data from all cameras, or
- the recording has no reconstruction latency data.

Two more limits depend on the machine and so apply only when set:
`SETTINGS_MAX_MS` (longest time one setting change may take) and
`RECONSTRUCT_MAX_P99_MS` (99th percentile of the reconstruction latency
histogram).

One run captures **two latency measurement points** and prints percentile
tables for both:

1. **Tracker-output latency** (`analyze_sse.py` on the model-server SSE
   capture): frame acquisition → detection → UDP → bundling → Kalman →
   pose-update publication. This is the latency a live consumer of the
   `/events` stream experiences.
2. **Reconstruction-latency histogram** (`analyze_hlog.py` on
   `reconstruct_latency_usec.hlog` from the `.braidz`): frame acquisition →
   kalman-estimate production in the tracker. Since the fix in commit
   "fix(flydra2): stamp reconstruction latency at estimate production", the
   two measurement points agree to within ~0.1 ms. (Before that fix the
   histogram was stamped when the braidz writer thread dequeued the row,
   which added the writer's queue delay — its ~1 s periodic gzip flush
   produced a spurious tail of tens of ms, quantized at frame-period
   multiples, that live consumers never saw.)

`decompose_latency.py` additionally separates camera-side timing (frame
production spread and cadence jitter, from `data2d_distorted` timestamps) from
downstream delay.

`camera_settings_load.py` changes the settings and reports, per camera, how
long a change took from the HTTP request until the camera's own event stream
showed the new value.

Trigger timestamps under FakeSync require the fix in commit "fix(braid):
populate trigger timestamps under FakeSync"; before it, simulated runs record
no latency data at all (empty hlog, NaN kalman timestamps and SSE latency).

## Baseline result (2026-07-11)

5 sim cameras, 2 insects, 100 fps, release, idle 16-core Linux machine
(~8% of one core per camera process):

| percentile | tracker output (SSE) | histogram (fixed) | histogram (before fix) |
|-----------:|---------------------:|------------------:|-----------------------:|
| P50        | 0.98 ms              | 0.87 ms           | 0.96 ms                |
| P99        | 1.20 ms              | 1.05 ms           | 20.4 ms                |
| P99.9      | 1.61 ms              | 1.39 ms           | 60.7 ms                |
| max        | 3.84 ms (n=27k)      | 2.26 ms (65 s run)| 99.9 ms                |

The published tracking output never exceeded 3.84 ms; the pre-fix histogram
tail was entirely the writer-flush artifact described above. Camera-side frame
production was synchronized to ≤0.5 ms across cameras with ≤0.8 ms cadence
jitter, and no packet drops or backpressure occurred.

Historical caveat (fixed): FakeSync used to synchronize each camera on its
first packet to *arrive* after synchronization began, which raced with the
frame clock — roughly 1 run in 7, a subset of cameras synchronized one frame
late, producing a hard one-frame-period latency floor and pairing
observations captured 10 ms apart. Since commit "fix(flydra2): anchor fake
sync to the frame clock, not packet arrival order", each camera's frame
numbering is anchored to a common wall-clock epoch via the frame acquisition
timestamps, which pairs the frames nearest in time. Residual cross-camera
spread reported by `decompose_latency.py` now reflects genuine phase offsets
between free-running cameras (bounded by half a frame period), not a sync
artifact.

## Camera settings changed during acquisition (2026-12-31)

5 sim cameras, 2 insects, 100 fps, release, 60 s, 5 exposure time changes
per second and camera, 16-core Linux machine. One run each.

Strand Camera reaches the camera between two frames, so a change takes up to
one frame period (10 ms here) plus the way there and back.

| how Strand Camera reaches the camera            | setting change P50 / P99 / max | reconstruction latency P50 / P99 / P99.9 / max |
|-------------------------------------------------|-------------------------------:|-----------------------------------------------:|
| no changes (30 s)                               | —                              | 0.32 / 0.68 / 1.68 / 2.02 ms                   |
| mutex, handed over after each frame             | 7.1 / 17.0 / 21.0 ms           | 0.34 / 0.91 / 10.31 / 10.38 ms                 |
| camera thread owns the camera, blocking calls   | 17.1 / 22.0 / 23.1 ms          | 0.44 / 10.31 / 10.57 / 10.82 ms                |
| camera thread owns the camera, one awaited call | 7.0 / 12.0 / 19.0 ms           | 0.33 / 0.78 / 1.36 / 1.58 ms                   |

The first two rows are the code as it is. In it, a setting change blocks the
thread that also processes the frames until the camera is free, which delays
a frame by one frame period now and then: the 10 ms in the P99.9 column. The
last two rows are a prototype that is not in this repository: a redesign to
consider after the 1.0.0 release, together with moving frame processing to a
thread of its own. Without the explicit fair unlock that the
mutex of parking_lot 0.13 needs (the regression this load was added for),
every camera stops at its first setting change and the run fails.

To hunt for a real tail, increase load: more insects/cameras in the scenario,
higher fps, or run with the machine's cores contended (e.g. `stress-ng`).
