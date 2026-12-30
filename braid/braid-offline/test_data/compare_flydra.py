# Copyright (C) The Strand-Braid Authors
# SPDX-License-Identifier: MIT OR Apache-2.0

"""Compare unsmoothed Flydra and Braid Kalman positions in the same world frame."""

import sys

import numpy as np
import tables
from scipy.optimize import linear_sum_assignment
from scipy.spatial.distance import cdist


# (radius in mm, minimum fraction of each file's positions matched).
# These are regression bounds for the two fixtures, not accuracy specifications.
BOUNDS = [(1, 0.50), (5, 0.75)]


def positions_by_frame(rows):
    if not len(rows):
        raise ValueError("no Kalman positions to compare")
    xyz = np.column_stack([rows[axis] for axis in "xyz"])
    if not np.isfinite(xyz).all():
        raise ValueError("non-finite Kalman position")
    order = np.argsort(rows["frame"])
    frames, starts = np.unique(rows["frame"][order], return_index=True)
    return dict(zip(frames, np.split(xyz[order], starts[1:]), strict=True))


def compare(reference, retracked):
    original = positions_by_frame(reference)
    result = positions_by_frame(retracked)
    matches = {radius: 0 for radius, _ in BOUNDS}
    # Object IDs and track boundaries can change. For each radius maximize
    # the number of one-to-one matches, so duplicates cannot reuse a point.
    for frame in original.keys() & result.keys():
        mm = 1000 * cdist(original[frame], result[frame])
        for radius in matches:
            within = mm <= radius
            pairs = linear_sum_assignment(within, maximize=True)
            matches[radius] += np.count_nonzero(within[pairs])

    report = []
    failed = False
    for radius, minimum in BOUNDS:
        count = matches[radius]
        recall = count / len(reference)
        precision = count / len(retracked)
        report.append(
            f"Within {radius} mm: {count} matches, "
            f"{recall:.2%} of {len(reference)} reference positions, "
            f"{precision:.2%} of {len(retracked)} retracked positions "
            f"(require {minimum:.0%} of each)"
        )
        if min(recall, precision) < minimum:
            failed = True
    if failed:
        raise AssertionError("insufficient agreement:\n" + "\n".join(report))
    return "\n".join(report)


def compare_files(source, output):
    with tables.open_file(source) as h5:
        # The legacy fixtures include 3D estimates beyond the 2D data.
        # Derive the window from the input, never from the retracked output.
        frames = h5.root.data2d_distorted.col("frame")
        reference = h5.root.kalman_estimates.read()
        if not len(frames):
            raise ValueError(f"{source} has no 2D detections")
        first, last = frames.min(), frames.max()
        inside = (first <= reference["frame"]) & (reference["frame"] <= last)
    with tables.open_file(output) as h5:
        report = compare(reference[inside], h5.root.kalman_estimates.read())
    print(f"{source}, frames {first}–{last}:\n{report}")


if __name__ == "__main__":
    compare_files(*sys.argv[1:])
