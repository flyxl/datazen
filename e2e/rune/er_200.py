"""Real stock Native ER timings with dashboard's immutable synthetic SQLite pair.

Pass one fixture directory (schema.sqlite + metadata.json) containing exactly 200
tables. Report a virtual-frame observation, CPU frame timings and process wall
time separately. No database/fixture source is written.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import sqlite3
import statistics
import subprocess
import sys
import time

from scenarios import tap, type_text


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def verify_fixture(root):
    db = root / "schema.sqlite"
    manifest = json.loads((root / "metadata.json").read_text())
    assert manifest["synthetic"] is True and manifest["variant"] in ("realistic", "stress")
    assert sha(db) == manifest["databaseSha256"]
    with sqlite3.connect(db.as_uri() + "?mode=ro&immutable=1", uri=True) as con:
        names = {r[0] for r in con.execute("SELECT name FROM sqlite_schema WHERE type='table'")}
        assert len(names) == manifest["tableCount"] == 200 and names == set(manifest["schema"])
        expected_nodes = {"er-box-" + name for name in names}
        expected_columns = set()
        expected_edges = set()
        for name in names:
            cols = list(con.execute("SELECT name FROM pragma_table_info(?) ORDER BY cid", (name,)))
            assert [r[0] for r in cols] == [c["name"] for c in manifest["schema"][name]["columns"]]
            fks = {r[0] for r in con.execute("SELECT id FROM pragma_foreign_key_list(?)", (name,))}
            assert len(fks) == len(manifest["schema"][name]["foreignKeys"])
            expected_columns.update(f"er-col-{name}-{i}" for i in range(len(cols)))
            expected_edges.update(f"er-edge-{name}-{i}" for i in range(len(fks)))
    assert len(expected_columns) == manifest["columnCount"]
    assert len(expected_edges) == manifest["declaredCount"]
    return db, manifest, expected_nodes, expected_columns, expected_edges


def timing(trace, open_ms, expected_nodes, expected_cols, expected_edges, end_ms=None, interaction_offset_ms=0):
    known, current = {}, {}
    phases, samples, interaction = {}, [], {}
    first_full_cpu = None
    for line in trace.open():
        frame = json.loads(line)
        if "t" not in frame or "quality" not in frame:
            continue
        t = frame["t"]
        if end_ms is not None and t >= end_ms:
            break
        for meta in frame.get("m", []):
            known[meta["id"]] = meta["nm"].rsplit("/", 1)[-1]
        for row in frame.get("e", []):
            current[row[0]] = row[1:6]
        for key in frame.get("g", []):
            current.pop(key, None)
        if t < open_ms:
            continue
        live = {known[i]: rect for i, rect in current.items() if i in known
                and rect[2] > 0 and rect[3] > 0 and rect[4] > 0}
        canvas = live.get("er-canvas")
        nodes, cols, edges = live.keys() & expected_nodes, live.keys() & expected_cols, live.keys() & expected_edges
        if canvas:
            phases.setdefault("shell_ms_from_open", t - open_ms)
        if canvas and nodes:
            phases.setdefault("first_catalog_card_ms_from_open", t - open_ms)
        if canvas and cols:
            phases.setdefault("first_structure_row_ms_from_open", t - open_ms)
        if canvas and cols == expected_cols:
            phases.setdefault("all_metadata_rows_mounted_ms_from_open", t - open_ms)
        cpu = frame["quality"]["cpu_ms"]
        if canvas and nodes == expected_nodes and cols == expected_cols and edges == expected_edges:
            if "all_nodes_rows_and_edges_mounted_ms_from_open" not in phases:
                phases["all_nodes_rows_and_edges_mounted_ms_from_open"] = t - open_ms
                first_full_cpu = cpu
        if canvas and "all_nodes_rows_and_edges_mounted_ms_from_open" not in phases:
            samples.append(cpu)
        for phase, bounds in {"search": (5200, 6290), "resize": (6300, 7390),
                              "zoom": (7400, 7790), "pan": (7800, 8390), "fit": (8400, 9600)}.items():
            if bounds[0] <= t - open_ms - interaction_offset_ms <= bounds[1]:
                purpose = interaction.setdefault(phase, {"cpu_ms": [], "world": [], "canvas": []})
                purpose["cpu_ms"].append(cpu)
                if "er-diagram-world" in live:
                    r = live["er-diagram-world"][:4]
                    if r not in purpose["world"]:
                        purpose["world"].append(r)
                if canvas and canvas[:4] not in purpose["canvas"]:
                    purpose["canvas"].append(canvas[:4])
    def stats(a):
        return None if not a else {"frames": len(a), "p50": statistics.median(a),
            "p95": sorted(a)[max(0, (95 * len(a) + 99) // 100 - 1)], "max": max(a)}
    for phase in interaction.values():
        phase["cpu_ms"] = stats(phase["cpu_ms"])
    return {"virtualTimeline": phases, "loadingCpuMs": stats(samples),
            "firstFullSceneFrameCpuMs": first_full_cpu, "interactionTrace": interaction}


class TraceWallObserver:
    """Stamp real monotonic wall observations of flushed Rune trace records.

    Stock Rune writes trace after submitting a frame. Both the click marker
    and trace can independently be delayed by buffering/polling, so report
    the observed marker-to-trace interval, not an upper bound or GPU latency.
    """
    def __init__(self, root, expected_nodes, expected_columns, expected_edges):
        self.root = root
        self.expected = expected_nodes | expected_columns | expected_edges
        self.paths = {"trace": root / "frames.jsonl", "stdout": root / "stdout.log"}
        self.streams = {}
        self.pending = {name: bytearray() for name in self.paths}
        self.keys = {}
        self.shown = set()
        self.mark = {}
        self.complete = {}
        self.closed_frame_ms = None

    def records(self, name):
        if name not in self.streams:
            try:
                self.streams[name] = self.paths[name].open("rb")
            except FileNotFoundError:
                return []
        stream = self.streams[name]
        pending = self.pending[name]
        pending.extend(stream.read())
        end = pending.rfind(b"\n")
        if end < 0: return []
        records = pending[:end].split(b"\n")
        del pending[:end + 1]
        return records

    def poll(self):
        for line in self.records("stdout"):
            match = re.fullmatch(rb"rune-mark er-(?:(warm)-)?open-dispatched ([0-9.]+)", line)
            if match:
                self.mark["warm" if match[1] else "cold"] = (
                    time.monotonic(), float(match[2]) * 1000, time.time_ns() // 1000)
        records = self.records("trace")
        if not records or "cold" not in self.mark:
            return
        for line in records:
            frame = json.loads(line)
            if "t" not in frame:
                continue
            for meta in frame.get("m", []):
                key = meta["nm"].rsplit("/", 1)[-1]
                if key in self.expected:
                    self.keys[meta["id"]] = key
            for row in frame.get("e", []):
                key = self.keys.get(row[0])
                if key is not None:
                    if row[3] > 0 and row[4] > 0 and row[5] > 0:
                        self.shown.add(key)
                    else:
                        self.shown.discard(key)
            for gone in frame.get("g", []):
                key = self.keys.get(gone)
                if key is not None:
                    self.shown.discard(key)
            phase = "warm" if "warm" in self.mark and frame["t"] >= self.mark["warm"][1] else "cold"
            if phase == "cold" and "cold" in self.complete and not self.shown and self.closed_frame_ms is None:
                self.closed_frame_ms = frame["t"]
            genuine_mount = phase == "cold" or self.closed_frame_ms is not None
            if genuine_mount and phase not in self.complete and self.shown == self.expected and frame["t"] >= self.mark[phase][1]:
                self.complete[phase] = {"ms": round((time.monotonic() - self.mark[phase][0]) * 1000, 1),
                                        "observedVirtualFrameMs": frame["t"],
                                        "clickObservedWallUs": self.mark[phase][2],
                                        "firstSubmitObservedWallUs": time.time_ns() // 1000}

    def finish(self):
        try:
            self.poll()
            observed = dict(self.complete)
            if "warm" in observed:
                observed["warm"]["priorSceneFullyGoneVirtualMs"] = self.closed_frame_ms
            return observed
        finally:
            for stream in self.streams.values():
                stream.close()


def exact_process_usage(command, env, root, timeout, observer=None):
    """Collect the one real Rune process (all its threads), not /proc snapshots."""
    start = time.monotonic()
    timed_out = False
    with (root / "stdout.log").open("w") as out, (root / "stderr.log").open("w") as err:
        with subprocess.Popen(command, env=env, cwd=root, stdout=out, stderr=err,
                              start_new_session=True) as child:
            while True:
                if observer is not None:
                    observer.poll()
                pid, status, usage = os.wait4(child.pid, os.WNOHANG)
                if pid:
                    break
                if time.monotonic() - start >= timeout:
                    timed_out = True
                    try:
                        os.killpg(child.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                    _, status, usage = os.wait4(child.pid, 0)
                    break
                time.sleep(.033)
            child.returncode = os.waitstatus_to_exitcode(status)
    return {
        "processExitCode": "timeout" if timed_out else child.returncode,
        "processWallMs": round((time.monotonic() - start) * 1000),
        "processUserCpuMs": round(usage.ru_utime * 1000, 3),
        "processSystemCpuMs": round(usage.ru_stime * 1000, 3),
        # Darwin reports bytes; Linux reports KiB. Both report a peak.
        "processPeakRssKiB": usage.ru_maxrss // 1024 if sys.platform == "darwin" else usage.ru_maxrss,
        "processResourceSource": f"{sys.platform} wait4; app process and its threads; full harness window",
        "wallObservedClickToFullSubmitMs": observer.finish() if observer is not None else None,
        "wallObservationMethod": "Monotonic clock from flushed click mark to full submitted-frame trace (33ms polling and buffering; not presented latency)",
    }


def phase_timing(stderr, observed):
    """Correlate one timer pair for each mounted epoch on Linux's wall clock."""
    epochs = {}
    for line in stderr.read_text().splitlines():
        if not line.startswith("datazen-er-timing "):
            continue
        fields = dict(item.split("=", 1) for item in line.split()[1:])
        phase = fields.pop("phase")
        epoch = int(fields.pop("epoch"))
        assert phase in ("host_ready", "ui_metadata_accepted", "layout_and_routes"), phase
        stages = epochs.setdefault(epoch, {})
        assert phase not in stages, (epoch, phase)
        stages[phase] = {name: int(value) for name, value in fields.items()}
    assert len(epochs) == len(observed), (epochs, observed)
    result = {}
    for (epoch, stages), (key, witness) in zip(sorted(epochs.items()), observed.items()):
        assert set(stages) == {"host_ready", "ui_metadata_accepted", "layout_and_routes"}, stages
        host, ui, layout = (stages[p] for p in ("host_ready", "ui_metadata_accepted", "layout_and_routes"))
        submitted = witness["firstSubmitObservedWallUs"]
        assert all(stage["tables"] == 200 for stage in stages.values()), stages
        wall = [stage.get("wall_us") for stage in (host, ui, layout)] + [submitted]
        anchored = None not in wall and wall == sorted(wall)
        result[key] = {"epoch": epoch, "hostQueueMs": host["queue_us"] / 1000,
            "driverBulkReadMs": host["read_us"] / 1000, "hostProjectMs": host["project_us"] / 1000,
            "layoutAndRoutesMs": layout["elapsed_us"] / 1000,
            "wallCorrelationAvailable": anchored,
            "hostReadyToUiAcceptedMs": (wall[1] - wall[0]) / 1000 if anchored else None,
            "layoutToObservedSubmitMs": (wall[3] - wall[2]) / 1000 if anchored else None}
    return result


def run(args):
    db, manifest, expected_nodes, expected_cols, expected_edges = verify_fixture(args.fixture.resolve())
    root = args.artifacts.resolve()
    root.mkdir(mode=0o700)
    local = root / "synthetic.sqlite"
    shutil.copyfile(db, local)
    local.chmod(0o400)
    config = {"connections": [{
        "id": "er200-synthetic", "name": "ER 200 synthetic", "databaseType": "sqlite",
        "database": str(local), "connectionTimeout": 30, "maxPoolSize": 4, "readOnly": True,
    }]}
    (root / "connections.json").write_text(json.dumps(config))
    (root / "settings.json").write_text(json.dumps({"ui": {"language": "en", "themeMode": args.theme}}))
    (root / "runtime").mkdir(mode=0o700)
    env = {**os.environ, "DATAZEN_NATIVE_KEYRING": "file", "DATAZEN_NATIVE_CONNECTIONS": str(root / "connections.json"),
           "XDG_DATA_HOME": str(root / "data"), "XDG_CONFIG_HOME": str(root / "config"),
           "XDG_CACHE_HOME": str(root / "cache"), "XDG_RUNTIME_DIR": str(root / "runtime")}
    env.pop("DATAZEN_NATIVE_KEYRING_PATH", None)
    if args.phase_timing:
        env["DATAZEN_ER_TIMING"] = "1"
    actions = [tap(.5, "conn-open-er200-synthetic"),
               {"t": 3, "type": "mark", "name": "er-open-dispatched"},
               tap(3, "home-quick-er-diagram")]
    open_t = 3
    cold_cutoff = None
    if args.warm:
        # Same process/session; still executes real close/reopen. The baseline
        # reuses its rich metadata cache; the bulk candidate rereads both
        # metadata queries. ELK cache clears on close, not a retained frame.
        cold_cutoff = 3.0 + args.cold_settle
        open_t = cold_cutoff + .7
        actions += [tap(cold_cutoff, "er-close"),
                    {"t": open_t, "type": "mark", "name": "er-warm-open-dispatched"},
                    tap(open_t, "home-quick-er-diagram")]
    offset = open_t - 3
    stop = (8 + offset) if args.warm else (3 + args.cold_settle)
    if args.interactions:
        if not args.warm:
            offset = max(0, args.cold_settle - 5)
        actions += [tap(8.2 + offset, "er-diagram-search"), type_text(8.4 + offset, "entity_100"),
                    {"t":9.3 + offset, "type":"resize", "dw":-288, "dh":-140, "dur":.4},
                    tap(10.4 + offset, "er-diagram-zoom-in"),
                    {"t":10.8 + offset, "type":"drag", "key":"er-minimap", "dx":22, "dy":17, "dur":.4},
                    tap(11.4 + offset, "er-diagram-fit-view")]
        stop = 12.6 + offset
    (root / "input.json").write_text(json.dumps(actions))
    cmd = [str(args.binary.resolve()), "--script", str(root / "input.json"),
           "--tree", str(root / "final.tree.json"), "--trace", str(root / "frames.jsonl"),
           "--realtime", "--fps", str(args.fps), "--at", str(stop), "--size", "1440x900", "--scale", "1"]
    if args.screenshot:
        cmd.extend(("--snap", str(root / "final.png")))
    observer = TraceWallObserver(root, expected_nodes, expected_cols, expected_edges)
    metrics = exact_process_usage(cmd, env, root, args.timeout, observer)
    code = metrics["processExitCode"]
    report = {"variant": manifest["variant"], "theme": args.theme, "binarySha256": sha(args.binary.resolve()),
              "fixtureSha256": sha(local), "plannedWindowSeconds": stop, "harnessFps": args.fps,
              "openPhase": "same-process warm reopen" if args.warm else "fresh process and connection",
              "expected": {"nodes": len(expected_nodes), "columns": len(expected_cols), "edges": len(expected_edges)},
              **metrics}
    trace = root / "frames.jsonl"
    if trace.is_file():
        if cold_cutoff is not None:
            report["coldOpenBeforeWarm"] = timing(
                trace, 3000, expected_nodes, expected_cols, expected_edges, cold_cutoff * 1000)
        report.update(timing(trace, open_t * 1000,
                             expected_nodes, expected_cols, expected_edges,
                             interaction_offset_ms=0 if args.warm else offset * 1000))
    tree = root / "final.tree.json"
    if tree.is_file():
        snapshot = json.loads(tree.read_text())
        elements = {e.get("key"): e for e in snapshot["elements"]
                    if not e.get("exiting") and e["opacity"] > 0 and e["rect"][2] > 0 and e["rect"][3] > 0}
        canvas = elements.get("er-canvas", {}).get("rect")
        def in_canvas(element):
            if canvas is None: return False
            x, y, w, h = element["rect"]
            cx, cy, cw, ch = canvas
            return x < cx + cw and y < cy + ch and x + w > cx and y + h > cy
        report["final"] = {"nodes": len(elements.keys() & expected_nodes),
                           "nodesIntersectingCanvas": sum(in_canvas(elements[k]) for k in elements.keys() & expected_nodes),
                           "edgesIntersectingCanvas": sum(in_canvas(elements[k]) for k in elements.keys() & expected_edges),
                           "viewport": snapshot["viewport"],
                           "searchMatchOpacity": elements.get("er-box-entity_100", {}).get("opacity"),
                           "searchNeighborOpacity": elements.get("er-box-entity_101", {}).get("opacity"),
                           "columns": len(elements.keys() & expected_cols),
                           "edges": len(elements.keys() & expected_edges),
                           "extraNodeKeys": sorted(k for k in elements if k and k.startswith("er-box-") and k not in expected_nodes),
                           "extraEdgeKeys": sorted(k for k in elements if k and k.startswith("er-edge-") and k not in expected_edges),
                           "tablesLabel": elements.get("er-table-count", {}).get("text"),
                           "relationLabel": elements.get("er-relationship-count", {}).get("text")}
    if args.phase_timing and code == 0:
        try:
            report["bulkPhaseTiming"] = phase_timing(root / "stderr.log", metrics["wallObservedClickToFullSubmitMs"])
        except (AssertionError, ValueError, KeyError) as error:
            report["bulkPhaseTimingError"] = str(error)
    (root / "receipt.json").write_text(json.dumps(report, ensure_ascii=False, indent=2))
    assert sha(local) == manifest["databaseSha256"] == sha(db), "fixture changed"
    assert code == 0, report
    assert "bulkPhaseTimingError" not in report, report
    assert metrics["processPeakRssKiB"] > 0 and metrics["processUserCpuMs"] > 0, report
    assert "cold" in report["wallObservedClickToFullSubmitMs"], report
    if args.warm:
        assert "warm" in report["wallObservedClickToFullSubmitMs"], report
        assert "all_nodes_rows_and_edges_mounted_ms_from_open" in report["coldOpenBeforeWarm"]["virtualTimeline"], report
    final = report["final"]
    assert {k: final[k] for k in report["expected"]} == report["expected"], report
    assert not final["extraNodeKeys"] and not final["extraEdgeKeys"], report
    assert re.search(r"\b200\b", final["tablesLabel"] or ""), report
    assert re.search(rf"\b{len(expected_edges)}\b", final["relationLabel"] or ""), report
    assert "all_nodes_rows_and_edges_mounted_ms_from_open" in report["virtualTimeline"], report
    if args.interactions:
        phases = report["interactionTrace"]
        assert len(phases["resize"]["canvas"]) > 1, report
        assert final["searchMatchOpacity"] > final["searchNeighborOpacity"], report
        assert phases["zoom"]["world"][-1][2:] != phases["resize"]["world"][-1][2:], report
        assert phases["pan"]["world"][-1][:2] != phases["zoom"]["world"][-1][:2], report
        assert phases["fit"]["world"][-1] != phases["pan"]["world"][-1], report
    return report


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("binary", type=Path)
    cli.add_argument("fixture", type=Path)
    cli.add_argument("artifacts", type=Path)
    cli.add_argument("--theme", choices=("light", "dark"), default="light")
    cli.add_argument("--fps", type=int, default=15)
    cli.add_argument("--timeout", type=float, default=120)
    cli.add_argument("--cold-settle", type=float, default=11, help="seconds from first click before closing/snapshot")
    cli.add_argument("--interactions", action="store_true")
    cli.add_argument("--phase-timing", action="store_true", help="require opt-in bulk metadata instrumentation")
    cli.add_argument("--warm", action="store_true", help="reopen ER in the same real Native process and session")
    cli.add_argument("--screenshot", action="store_true")
    print(json.dumps(run(cli.parse_args()), ensure_ascii=False, indent=2))
