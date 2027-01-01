"""Summarize opt-in ER view timings, not Rune runtime/presented frame latency.

Run the ordinary er_200.py journey with DATAZEN_ER_FRAME_TIMING=1, then
pass its stderr.log here. A no-interactions journey measures steady frames;
an interactive journey's later samples also include gesture/reflow work.
"""
import argparse
from collections import defaultdict
import json
import math
from pathlib import Path
import re
import statistics

PREFIX = "datazen-er-frame-timing "
PHASES = (
    "catalog_dto_us", "layout_routes_us", "captions_us",
    "decoration_us", "canvas_el_us", "shell_el_us",
)
FIELDS = ("epoch", "tables", "nodes", "edges", "ready", *PHASES)
PATTERN = re.compile(PREFIX + " ".join(
    f"{field}=(?P<{field}>[0-9]+)" for field in FIELDS
))


def parse(lines):
    """Reject malformed observer records; ignore unrelated application logs."""
    for line in lines:
        if not line.startswith(PREFIX):
            continue
        match = PATTERN.fullmatch(line.rstrip("\n"))
        if match is None:
            raise ValueError("malformed ER frame timing record")
        sample = {field: int(value) for field, value in match.groupdict().items()}
        if sample["ready"] not in (0, 1):
            raise ValueError("invalid ER frame readiness flag")
        yield sample


def stats(values):
    values = sorted(values)
    return {
        "p50": statistics.median(values),
        "p95": values[math.ceil(len(values) * .95) - 1],
        "max": values[-1],
    }


def summarize(samples):
    groups = defaultdict(list)
    unready = 0
    for sample in samples:
        if not sample["ready"]:
            unready += 1
            continue
        key = tuple(sample[field] for field in FIELDS[:4])
        groups[key].append({phase: sample[phase] for phase in PHASES})
    if not groups:
        raise ValueError("no ready ER view timing samples")
    output = []
    for key, views in groups.items():
        first, *later = views
        step = dict(zip(FIELDS[:4], key))
        step.update(firstReadyUs=first, laterReadySamples=len(later))
        if later:
            step["laterReadyUs"] = {
                phase: stats([view[phase] for view in later]) for phase in PHASES
            }
            step["laterReadyTotalUs"] = stats([sum(view.values()) for view in later])
        output.append(step)
    return {
        "scope": "ER view construction only (not Rune runtime layout/paint/presented frame latency)",
        "unreadySamples": unready,
        "readyGroups": output,
    }


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("stderr", type=Path)
    args = cli.parse_args()
    try:
        with args.stderr.open() as log:
            print(json.dumps(summarize(parse(log)), indent=2))
    except ValueError as error:
        cli.error(str(error))
