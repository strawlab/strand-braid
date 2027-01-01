"""Small offline checks for the BRAIDZ example."""

import gzip
import io
import unittest
import zipfile

import numpy as np

from braid_rerun_replay_three_bees.__main__ import camera_centers, capture_us


class TestTracking(unittest.TestCase):
    def test_capture_time(self) -> None:
        # First camera frame, independently decoded by Strand-Braid's show-timestamps.
        sei = b"MISPmicrosectime" + bytes.fromhex("1f 0006 ff 4134 ff 0a72 ff 32aa")
        self.assertEqual(capture_us(sei), 1760541629625002)
        for malformed in (b"", sei[:-1], sei.replace(b"\xff", b"\x00"), sei.replace(b"MISP", b"xxxx")):
            with self.assertRaises(ValueError):
                capture_us(malformed)

    def test_camera_id_and_center(self) -> None:
        # A non-unit scale and a camera number unrelated to the XML index.
        with zipfile.ZipFile(io.BytesIO(), "w") as archive:
            archive.writestr("cam_info.csv.gz", gzip.compress(b"camn,cam_id\n7,left\n"))
            archive.writestr(
                "calibration.xml",
                """<multi_camera_reconstructor>
                    <single_camera_calibration>
                      <cam_id>left</cam_id>
                      <calibration_matrix>0 -4 0 8; 4 0 0 -4; 0 0 2 -6</calibration_matrix>
                    </single_camera_calibration>
                </multi_camera_reconstructor>""",
            )
            np.testing.assert_allclose(camera_centers(archive)[7], [1, 2, 3])
