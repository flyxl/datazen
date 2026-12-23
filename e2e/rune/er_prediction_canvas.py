"""Verify the mounted ER prediction legend and edge counts with sealed SQLite fixtures."""
import argparse
import json
from pathlib import Path
import unittest
import xml.etree.ElementTree as xml

import run
from er_prediction import generate, sha
from scenarios import tap, visible


class ErPredictionCanvasJourney(run.NativeJourneys):
    def setup_fixture(self, scenario, theme="light"):
        sealed = self.root / "sealed"
        manifest = generate(sealed)
        fixture = manifest["scenarios"][scenario]
        database = sealed / fixture["database"]
        self.store.write_text(json.dumps({"connections": [{
            "id": "er-prediction-fixture",
            "name": "ER prediction fixture",
            "databaseType": "sqlite",
            "database": str(database),
            "readOnly": True,
            "connectionTimeout": 30,
            "maxPoolSize": 4,
        }]}))
        (self.root / "settings.json").write_text(json.dumps({
            "ui": {"language": "en", "themeMode": theme},
        }))
        return database, fixture

    def test_prediction_toggle_preserves_declared_relationships(self):
        self.verify_prediction_toggle("light")

    def test_dark_prediction_toggle_preserves_declared_relationships(self):
        self.verify_prediction_toggle("dark")

    def verify_prediction_toggle(self, theme):
        database, fixture = self.setup_fixture("four", theme)
        svg = self.root / "prediction.svg"
        png = self.root / "prediction.png"
        steps = [
            tap(.5, "conn-open-er-prediction-fixture"),
            tap(3.2, "home-quick-er-diagram"),
            tap(5.8, "er-diagram-toggle-prediction"),
            tap(7.7, "er-export-svg"),
            {"t": 8.2, "type": "file-dialog", "path": str(svg)},
            tap(9.4, "er-export-png"),
            {"t": 10.0, "type": "file-dialog", "path": str(png)},
            tap(12.0, "er-diagram-toggle-prediction"),
        ]
        final = self.replay(steps, until=13.4, size="1440x900", theme=theme,
                            checkpoints=(5.4, 7.4))
        before, enabled = (json.loads((self.root / f"tree.{index}.json").read_bytes())
                           for index in range(2))

        if run.ARTIFACTS:
            for name, tree in (("prediction-off", before), ("prediction-on", enabled)):
                (run.ARTIFACTS / f"{name}-{theme}.tree.json").write_text(json.dumps(tree, indent=2))

        def edges(tree, predicted):
            return {node["key"] for node in tree["elements"]
                    if (node.get("key") or "").startswith("er-edge-")
                    and node["key"].startswith("er-edge-prediction-") == predicted
                    and not node.get("exiting") and node["opacity"] > 0}

        for tree in (before, enabled, final):
            self.expect_rendered(tree, key="er-legend-declared-count",
                                 text=str(fixture["counts"]["declared"]))
            self.assertEqual(edges(tree, predicted=False), {'er-edge-Line."Detail-0'})
            self.assertFalse(visible(tree, key="er-edge-Line.\"Detail-1"))
        self.assertFalse(edges(before, predicted=True))
        # The ER view renders the two tied Team candidates as faint hints.
        # The sealed fixture's expected_inferred count is the confident subset.
        confident = fixture["counts"]["expected_inferred"]
        ambiguous = 2
        self.expect_rendered(enabled, key="er-predicted-count", text=str(confident + ambiguous))
        self.assertEqual(len(edges(enabled, predicted=True)), confident + ambiguous)
        self.assertFalse(edges(final, predicted=True))
        self.expect_rendered(final, key="er-predicted-count", text="0")
        # Table collapse chevrons also serialize as polylines, but at 1.2pt.
        strokes = [line for line in xml.parse(svg).findall(".//{http://www.w3.org/2000/svg}polyline")
                   if line.attrib.get("stroke-width") == "1.5"]
        strong = [stroke for stroke in strokes if stroke.attrib.get("stroke-dasharray") == "4 3"]
        faint = [stroke for stroke in strokes if stroke.attrib.get("stroke-dasharray") == "2 5"]
        solid = [stroke for stroke in strokes if "stroke-dasharray" not in stroke.attrib]
        self.assertEqual((len(strong), len(faint), len(solid)), (confident, ambiguous, 1))
        self.assertTrue(all(float(stroke.attrib["stroke-opacity"]) < float(strong[0].attrib["stroke-opacity"])
                            for stroke in faint))
        png_bytes = png.read_bytes()
        self.assertEqual(png_bytes[:16], b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        self.assertTrue(all(int.from_bytes(png_bytes[end-4:end]) > 0 for end in (20, 24)))
        if run.ARTIFACTS:
            (run.ARTIFACTS / f"prediction-{theme}.png").write_bytes(png_bytes)
            (run.ARTIFACTS / f"prediction-{theme}.svg").write_bytes(svg.read_bytes())
        self.assertEqual(sha(database), fixture["database_sha256"])

    def test_large_prediction_preserves_the_canvas_at_the_layout_limit(self):
        database, fixture = self.setup_fixture("two_hundred")
        enabled = self.replay([
            tap(.5, "conn-open-er-prediction-fixture"),
            tap(3.2, "home-quick-er-diagram"),
            tap(6.3, "er-diagram-toggle-prediction"),
        ], until=10, size="1440x900", theme="light", checkpoints=(5.8,), fps=8)
        before = json.loads((self.root / "tree.0.json").read_bytes())
        expected_boxes = {f"er-box-{kind}{index:03}"
                          for kind in ("line", "parent") for index in range(100)}
        expected_declared = {f"er-edge-line{index:03}-0" for index in range(40)}
        for tree in (before, enabled):
            keys = [node.get("key") or "" for node in tree["elements"]
                    if not node.get("exiting") and node["opacity"] > 0]
            self.assertCountEqual([key for key in keys if key.startswith("er-box-")],
                                  expected_boxes)
            self.assertCountEqual([key for key in keys if key.startswith("er-edge-line")],
                                  expected_declared)
        confident = fixture["counts"]["expected_inferred"]
        strokes = [node for node in enabled["elements"]
                   if (node.get("key") or "").startswith("er-edge-prediction-")
                   and not node.get("exiting") and node["opacity"] > 0]
        self.assertEqual(len(strokes), confident)
        self.expect_rendered(before, key="er-predicted-count", text="0")
        self.expect_rendered(enabled, key="er-predicted-count", text=str(confident))
        status = [node.get("text") for node in enabled["elements"]
                  if node.get("key") == "er-relationship-count" and not node.get("exiting")]
        self.assertEqual(len(status), 1)
        self.assertRegex(status[0], r"^60 relationships · [1-9]\d* ambiguous hints hidden")

        settings_file = self.root / "settings.json"
        settings = json.loads(settings_file.read_bytes())
        self.assertIs(settings.get("enableFkPrediction"), True)
        settings["ui"]["themeMode"] = "dark"
        settings_file.write_text(json.dumps(settings))
        screenshot = run.ARTIFACTS / "large-prediction-dark.png" if run.ARTIFACTS else None
        restarted = self.replay([
            tap(.5, "conn-open-er-prediction-fixture"),
            tap(3.2, "home-quick-er-diagram"),
        ], until=7, size="1440x900", theme="dark", fps=8, snap=screenshot)
        self.expect_rendered(restarted, key="er-predicted-count", text=str(confident))
        self.expect_rendered(restarted, key="er-relationship-count", text=status[0])
        self.assertEqual(sha(database), fixture["database_sha256"])


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--binary", required=True, type=Path)
    cli.add_argument("--artifacts", type=Path)
    args = cli.parse_args()
    run.BINARY = args.binary.resolve(strict=True)
    run.ARTIFACTS = args.artifacts
    if run.ARTIFACTS:
        run.ARTIFACTS.mkdir(parents=True, exist_ok=True)
    tests = unittest.TestSuite([
        ErPredictionCanvasJourney("test_prediction_toggle_preserves_declared_relationships"),
        ErPredictionCanvasJourney("test_dark_prediction_toggle_preserves_declared_relationships"),
        ErPredictionCanvasJourney("test_large_prediction_preserves_the_canvas_at_the_layout_limit"),
    ])
    result = unittest.TextTestRunner(verbosity=2).run(tests)
    raise SystemExit(not result.wasSuccessful())
