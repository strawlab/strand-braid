# /// script
# requires-python = ">=3.9"
# dependencies = ["requests", "hdrhistogram"]
# ///
"""Change a camera setting on every camera of a running Braid, again and again,
and measure how long each change takes.

Usage: camera_settings_load.py <braid_url> <duration_s> <rate_hz> <out_csv>
           [--max-ms LIMIT]

Each camera gets `rate_hz` exposure-time changes per second, at random moments
so that they are spread over the frame period. A change counts as done when the
camera's own event stream reports the new exposure time. That covers the whole
path a change takes when a person moves a slider in the browser: HTTP request,
camera command queue, the camera itself, and the state update back out.

Writes one row per change (camera, send time, latency in seconds; the latency
is empty for a change that was never reported) and prints percentiles for each
camera. Exits non-zero if a change was not reported within 5 s or, with
`--max-ms`, if one took longer than that limit.
"""
import argparse
import csv
import json
import random
import sys
import threading
import time
import urllib.parse

import requests
from hdrh.histogram import HdrHistogram

PCTS = [50, 90, 99, 99.9, 100]
# Two values, so that every change is a change.
EXPOSURES_USEC = [1000.0, 2000.0]
ACK_TIMEOUT_S = 5.0


def sse_json(response, event_name):
    """Yield the JSON payload of each `event_name` server-sent event."""
    current = None
    for line in response.iter_lines(decode_unicode=True):
        if line.startswith("event: "):
            current = line[len("event: "):]
        elif line.startswith("data: ") and current == event_name:
            yield json.loads(line[len("data: "):])


def camera_urls(braid_url):
    """The name and HTTP address of every camera connected to Braid."""
    session = requests.session()
    session.get(braid_url).raise_for_status()
    events_url = urllib.parse.urljoin(braid_url, "braid-events")
    with session.get(events_url, stream=True, timeout=(5, 30),
                     headers={"Accept": "text/event-stream"}) as r:
        r.raise_for_status()
        state = next(sse_json(r, "braid"))
    urls = {}
    for cam in state["connected_cameras"]:
        info = cam["strand_cam_http_server_info"]["Server"]
        urls[cam["name"]] = "http://%s/" % info["addr"]
    return urls


class Camera:
    """One camera: its event stream, and the changes sent to it."""

    def __init__(self, name, url):
        self.name = name
        self.url = url
        self.session = requests.session()
        self.session.get(url).raise_for_status()
        self.exposure = None
        self.changed = threading.Condition()
        self.rows = []
        events = self.session.get(
            urllib.parse.urljoin(url, "strand-cam-events"), stream=True,
            headers={"Accept": "text/event-stream"})
        events.raise_for_status()
        threading.Thread(target=self.follow, args=(events,), daemon=True).start()

    def follow(self, events):
        for state in sse_json(events, "strand-cam"):
            with self.changed:
                self.exposure = state["exposure_time"]["current"]
                self.changed.notify_all()

    def set_exposure(self, value):
        """Set the exposure time. Return the seconds until it was reported."""
        sent = time.time()
        r = self.session.post(urllib.parse.urljoin(self.url, "callback"),
                              json={"ToCamera": {"SetExposureTime": value}})
        r.raise_for_status()
        with self.changed:
            done = self.changed.wait_for(lambda: self.exposure == value,
                                         timeout=ACK_TIMEOUT_S)
        latency = time.time() - sent if done else None
        self.rows.append((self.name, sent, latency))
        return latency

    def run(self, duration, rate_hz):
        deadline = time.time() + duration
        i = 0
        while time.time() < deadline:
            # Exponential gaps: the changes arrive at random moments.
            time.sleep(random.expovariate(rate_hz))
            i += 1
            if self.set_exposure(EXPOSURES_USEC[i % 2]) is None:
                # The camera does not answer. More changes would only queue up.
                return


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("braid_url")
    parser.add_argument("duration_s", type=float)
    parser.add_argument("rate_hz", type=float)
    parser.add_argument("out_csv")
    parser.add_argument("--max-ms", type=float, default=None)
    args = parser.parse_args()

    cameras = [Camera(name, url) for name, url in sorted(camera_urls(args.braid_url).items())]
    if not cameras:
        sys.exit("FAILED: Braid reports no connected cameras")
    threads = [threading.Thread(target=cam.run, args=(args.duration_s, args.rate_hz))
               for cam in cameras]
    for t in threads:
        t.start()
    for t in threads:
        t.join()

    with open(args.out_csv, "w", newline="") as f:
        w = csv.writer(f)
        w.writerow(["camera", "send_time", "latency_s"])
        for cam in cameras:
            w.writerows(cam.rows)

    print("  {:<10s} {:>6s} {:>6s} ".format("camera", "count", "lost")
          + " ".join(f"P{p:<7g}" for p in PCTS) + " (ms)")
    total = HdrHistogram(1, 60_000_000, 3)
    lost_total = 0
    for cam in cameras:
        hist = HdrHistogram(1, 60_000_000, 3)
        lost = 0
        for _, _, latency in cam.rows:
            if latency is None:
                lost += 1
            else:
                hist.record_value(max(1, round(latency * 1e6)))
        total.add(hist)
        lost_total += lost
        print_row(cam.name, hist, lost)
    print_row("TOTAL", total, lost_total)

    if lost_total:
        sys.exit(f"FAILED: {lost_total} setting change(s) were not reported "
                 f"within {ACK_TIMEOUT_S:g} s")
    if total.get_total_count() == 0:
        sys.exit("FAILED: no setting change was sent")
    worst_ms = total.get_max_value() / 1000.0
    if args.max_ms is not None and worst_ms > args.max_ms:
        sys.exit(f"FAILED: a setting change took {worst_ms:.1f} ms "
                 f"(limit {args.max_ms:g} ms)")


def print_row(name, hist, lost):
    vals = " ".join(f"{hist.get_value_at_percentile(p) / 1000.0:8.2f}" for p in PCTS)
    print(f"  {name:<10s} {hist.get_total_count():>6d} {lost:>6d} {vals}")


if __name__ == "__main__":
    main()
