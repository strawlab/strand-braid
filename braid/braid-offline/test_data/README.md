# Workflow2 for retracking:

# For 3D multi-camera data

See `retrack-demo.sh` for the conversion and plotting demo.

## Numerical regression tests

From `braid/braid-offline`, with the Flydra Python environment from the
`test_flydra2` GitLab job active, run

```sh
cargo build --release
python -m unittest discover -s test_data -p test_compare_flydra.py
PATH="../../target/release:$PATH" cargo test --release --test test-new-kalmanize-vs-flydra1 -- --ignored --nocapture
```

The two tests retrack the original 2D detections and convert the result back
to HDF5. To compare an existing pair of files, run
`python test_data/compare_flydra.py original.h5 retracked.h5`.

The reference files contain estimates beyond the time span of the available
2D input. Only reference positions between the first and last input frames
are eligible. Every retracked position counts, including those in frames
without a reference position.

For each distance threshold, the test finds the largest number of one-to-one
matches between 3D Kalman positions in the same frame. It checks both the
fraction of reference points recovered and the fraction of retracked points
supported by the reference. Object IDs may change, so this measures spatial
agreement and does not check identity through crossings.

The thresholds allow for differences in track starts, ends and fragmentation.
On the two fixtures the smaller of the two fractions was about 81% and 62%
within 1 mm, and 85% and 82% within 5 mm (standard and water respectively).
The tests require 50% and 75% respectively, leaving room for variation.
These are comparisons against the original tracker. Ground truth accuracy remains unmeasured.

# For 2D single-camera data

```
cargo run --no-default-features --bin braid-offline-retrack --  -d test_data/20180330_113743.short -o /tmp/k2d.braidz
python test_data/plot_csv_dir.py /tmp/k2d
```

**Also, see tests in `flydra2/tests`.**
