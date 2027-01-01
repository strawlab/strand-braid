"""Replay a Braid recording in Rerun. Explore video and 3D tracks of three honey bees."""

from __future__ import annotations

import argparse
import csv
import gzip
import hashlib
import io
import xml.etree.ElementTree as ET
import zipfile
from collections import defaultdict
from collections.abc import Iterator
from pathlib import Path
from urllib.request import Request, urlopen

import av
import numpy as np
import rerun as rr
import rerun.blueprint as rrb
import trimesh

DATASET = "20251015_172023_three-bees-in-tunnel-example-v1"
URL = f"https://strawlab-cdn.com/assets/braid-examples/three-bees-in-tunnel/v1/{DATASET}.zip"
SHA256 = "164c28ce983d3b77004003d3297de4445ebdd09e49d8f71ae9ebe9edfcf8690d"
FRAMES = range(811, 1017)
COLORS = {1: (75, 229, 237), 3: (255, 144, 198), 8: (192, 237, 101)}
MOVIE_CAMERA = "Basler-40290626"

DESCRIPTION = """
# Replay a Braid recording in Rerun

Braid recorded the video and tracked three honey bees in 3D. Watch bees **1** and **8** fly towards the flower as **3** stays near the entrance.
Drag to orbit the tunnel. Rays connect each estimate to the cameras that contributed.

The camera holds each image and its detection rings until the next exposure.
The recorded tracks update at 40 Hz. [Compare the replay in the Braid guide](https://strawlab.github.io/strand-braid/examples/three-bees-in-tunnel.html).

[Braid](https://strawlab.org/braid/) has [built-in Rerun support](https://strawlab.github.io/strand-braid/braidz-files.html#visualizing-with-rerun)
for live tracking, opening BRAIDZ recordings and exporting RRD files.

[Harrap & Straw (2026)](https://doi.org/10.21769/BioProtoc.5901) ·
[Data](https://doi.org/10.5281/zenodo.18480289) · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
Selected tracks, resized video and simplified tunnel geometry.
""".strip()


def dataset(path: Path | None) -> zipfile.ZipFile:
    if path is None:
        request = Request(URL, headers={"User-Agent": "Strand-Braid/1.0 (Rerun example; https://strawlab.org/braid/)"})
        with urlopen(request, timeout=60) as response:
            data = response.read()
    else:
        data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != SHA256:
        raise ValueError(f"Unexpected SHA-256 for {DATASET}.zip")
    return zipfile.ZipFile(io.BytesIO(data))


def rows(archive: zipfile.ZipFile, table: str) -> Iterator[dict[str, str]]:
    with archive.open(f"{table}.csv.gz") as file, gzip.open(file, "rt", encoding="utf-8") as text:
        yield from csv.DictReader(text)


def camera_centers(archive: zipfile.ZipFile) -> dict[int, np.ndarray]:
    cameras = {row["cam_id"]: int(row["camn"]) for row in rows(archive, "cam_info")}
    centers = {}
    for camera in ET.fromstring(archive.read("calibration.xml")).findall("single_camera_calibration"):
        # A camera's optical center lies in the null space of its projection matrix.
        matrix = camera.findtext("calibration_matrix", "").replace(";", " ")
        p = np.fromstring(matrix, sep=" ").reshape(3, 4)
        centers[cameras[camera.findtext("cam_id", "")]] = np.linalg.solve(p[:, :3], -p[:, 3])
    return centers


def log_tunnel(stl: bytes) -> None:
    mesh = trimesh.load_mesh(io.BytesIO(stl), file_type="stl")
    # Keep sharp edges, excluding fine CAD details that obscure the tracks.
    edges = mesh.vertices[mesh.face_adjacency_edges[mesh.face_adjacency_angles > 0.5]]
    edges = edges[np.linalg.norm(edges[:, 1] - edges[:, 0], axis=1) > 0.002]
    rr.log("world/tunnel", rr.LineStrips3D(edges, colors=[107, 133, 158], radii=0.001), static=True)


def capture_us(data: bytes) -> int:
    """Read Strand Camera's MISP timestamp from the H.264 frame's SEI message."""
    if len(data) != 28 or not data.startswith(b"MISPmicrosectime") or data[19::3] != b"\xff" * 3:
        raise ValueError("Missing or malformed MISP timestamp")
    return int.from_bytes(data[17:19] + data[20:22] + data[23:25] + data[26:28], "big")


def log_video(movie: bytes, times: dict[int, int], detections: dict[int, list[tuple[int, np.ndarray]]]) -> None:
    # The movie is subsampled at irregular intervals. Match in capture time,
    # never by frame index. Both timestamps derive from the same clock.
    by_time = {t: frame for frame, t in times.items()}
    start = times[FRAMES.start]
    previous = -1
    count = 0
    angle = np.linspace(0, 2 * np.pi, 33)
    ring = 13 * np.column_stack((np.cos(angle), np.sin(angle)))
    with av.open(io.BytesIO(movie)) as container:
        for image in container.decode(video=0):
            side = image.side_data.get("SEI_UNREGISTERED")
            t = capture_us(bytes(side) if side is not None else b"")
            if t < start:
                continue
            if t > times[FRAMES[-1]]:
                break
            if t <= previous or t not in by_time:
                raise ValueError(f"Unmatched or repeated camera timestamp {t} µs")
            previous = t
            count += 1
            rr.set_time("flight", duration=(t - start) / 1e6)
            gray = image.reformat(width=960, height=600, format="gray").to_ndarray()
            rr.log("camera", rr.Image(gray).compress(jpeg_quality=90))
            rings = []
            colors = []
            for obj, xy in detections[by_time[t]]:
                rings.append(xy / 2 + ring)
                colors.append(COLORS[obj])
            rr.log("camera/detections", rr.LineStrips2D(rings, colors=colors, radii=1.8))
    if count != 82:
        raise ValueError(f"Expected 82 images in the selected clip, found {count}")


def log_tracking(archive: zipfile.ZipFile, movie: bytes) -> None:
    centers = camera_centers(archive)
    rr.log("world", rr.ViewCoordinates.RIGHT_HAND_Z_UP, static=True)
    rr.log(
        "world/cameras",
        rr.Points3D(list(centers.values()), labels=[f"C{n}" for n in centers], colors=[235, 197, 122], radii=0.022),
        static=True,
    )

    (movie_id,) = [int(r["camn"]) for r in rows(archive, "cam_info") if r["cam_id"] == MOVIE_CAMERA]
    pixels = {
        (int(r["frame"]), int(r["frame_pt_idx"])): np.array([float(r["x"]), float(r["y"])])
        for r in rows(archive, "data2d_distorted")
        if int(r["camn"]) == movie_id and int(r["frame"]) in FRAMES
    }
    contributions: dict[tuple[int, int], list[np.ndarray]] = defaultdict(list)
    detections: dict[int, list[tuple[int, np.ndarray]]] = defaultdict(list)
    for row in rows(archive, "data_association"):
        frame, obj, cam = (int(row[k]) for k in ("frame", "obj_id", "cam_num"))
        if frame in FRAMES and obj in COLORS:
            contributions[frame, obj].append(centers[cam])
            if cam == movie_id:
                detections[frame].append((obj, pixels[frame, int(row["pt_idx"])]))

    estimates = {}
    times = {}
    for row in rows(archive, "kalman_estimates"):
        frame, obj = int(row["frame"]), int(row["obj_id"])
        if frame in FRAMES and obj in COLORS:
            t = round(float(row["timestamp"]) * 1e6)
            if times.setdefault(frame, t) != t or (frame, obj) in estimates:
                raise ValueError(f"Inconsistent estimates at frame {frame}")
            estimates[frame, obj] = np.array([float(row[k]) for k in ("x", "y", "z", "xvel", "yvel", "zvel")])

    if not np.all(np.diff([times[f] for f in FRAMES]) == 25_000):
        raise ValueError("Expected uninterrupted 40 Hz tracking")

    for obj, color in COLORS.items():
        rr.log(f"speed/{obj}", rr.SeriesLines(colors=color, names=f"Bee {obj}", widths=2), static=True)
        track = np.array([estimates[f, obj] for f in FRAMES])
        for i, frame in enumerate(FRAMES):
            rr.set_time("flight", duration=(times[frame] - times[FRAMES.start]) / 1e6)
            bee = f"world/bee_{obj}"
            pos = track[i, :3]
            rr.log(bee, rr.Points3D([pos], colors=color, radii=0.016, labels=[str(obj)]))
            rr.log(f"{bee}/trail", rr.LineStrips3D([track[max(0, i - 119) : i + 1, :3]], colors=color, radii=0.005))
            rays = [[cam, pos] for cam in contributions[frame, obj]]
            rr.log(f"{bee}/rays", rr.LineStrips3D(rays, colors=[*color, 125], radii=0.002))
            rr.log(f"speed/{obj}", rr.Scalars(np.linalg.norm(track[i, 3:])))
    log_video(movie, times, detections)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, help="Local copy of the example ZIP")
    rr.script_add_args(parser)
    args = parser.parse_args()
    blueprint = rrb.Blueprint(
        rrb.Horizontal(
            rrb.Vertical(
                rrb.Spatial3DView(
                    name="Five cameras · 40 Hz",
                    origin="/world",
                    line_grid=False,
                    eye_controls=rrb.EyeControls3D(
                        position=[-1.10, 2.54, 1.46], look_target=[-0.25, 0.15, 0.53], eye_up=[0, 0, 1]
                    ),
                ),
                rrb.TimeSeriesView(name="Flight speed · m/s", origin="/speed"),
                row_shares=[3, 1.3],
            ),
            rrb.Vertical(
                rrb.Spatial2DView(name="Camera C1 · measured detections", origin="/camera"),
                rrb.TextDocumentView(name="About Braid", origin="/about"),
                row_shares=[1.2, 1],
            ),
            column_shares=[1.45, 1],
        ),
        rrb.TimePanel(timeline="flight", playback_speed=1 / 3, loop_mode="All", state="collapsed"),
        rrb.SelectionPanel(state="collapsed"),
        rrb.BlueprintPanel(state="collapsed"),
    )
    with dataset(args.archive) as example:
        rr.script_setup(args, "rerun_example_braid_rerun_replay_three_bees", default_blueprint=blueprint)
        rr.log("about", rr.TextDocument(DESCRIPTION, media_type=rr.MediaType.MARKDOWN), static=True)
        log_tunnel(example.read(f"{DATASET}/tunnelonlywithflower.stl"))
        with zipfile.ZipFile(io.BytesIO(example.read(f"{DATASET}/20251015_172023_original.braidz"))) as archive:
            log_tracking(archive, example.read(f"{DATASET}/movie20251015_172029.646554245_{MOVIE_CAMERA}.mp4"))
    rr.script_teardown(args)


if __name__ == "__main__":
    main()
