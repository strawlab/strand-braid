# Copyright (C) The Strand-Braid Authors
# SPDX-License-Identifier: MIT OR Apache-2.0

import unittest

import numpy as np

from compare_flydra import compare


def positions(*points):
    """Make (frame, x, y, z) rows with coordinates in metres."""
    return np.array(
        list(points), dtype=[("frame", "i8"), ("x", "f8"), ("y", "f8"), ("z", "f8")]
    )


class PositionComparison(unittest.TestCase):
    def test_assignment_ignores_row_order(self):
        # Both outputs are within 5 mm of the first point, only one is near the second.
        # A greedy assignment can miss the second match.
        original = positions((7, 0, 0, 0), (7, 0.0054, 0, 0), (8, 1, 0, 0))
        result = positions((8, 1, 0, 0), (7, 0.0006, 0, 0), (7, -0.0008, 0, 0))
        compare(original, result)

    def test_duplicate_cannot_cover_a_missing_point(self):
        original = positions((1, 0, 0, 0), (1, 0, 0, 1))
        with self.assertRaises(AssertionError):
            compare(original, positions((1, 0, 0, 0), (1, 0, 0, 0)))

    def test_missing_and_extra_frames_count(self):
        one = positions((1, 0, 0, 0))
        two = positions((1, 0, 0, 0), (2, 0, 0, 0))
        for reference, result in [(one, two), (two, one), (one, two[1:])]:
            with self.assertRaises(AssertionError):
                compare(reference, result)

    def test_each_radius_matters(self):
        original = positions((1, 0, 0, 0), (2, 0, 0, 0))
        for result in [
            positions((1, 0, 0.002, 0), (2, 0, 0.002, 0)),
            positions((1, 0, 0, 0), (2, 0, 0, 0.006)),
        ]:
            with self.assertRaises(AssertionError):
                compare(original, result)

    def test_invalid_positions_are_not_discarded(self):
        original = positions((1, 0, 0, 0))
        for invalid in [positions(), positions((1, np.nan, 0, 0))]:
            with self.assertRaises(ValueError):
                compare(original, invalid)
