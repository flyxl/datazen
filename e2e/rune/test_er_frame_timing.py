"""Tests the anonymous diagnostic contract without compiling or running Native."""
import unittest

from er_frame_timing import FIELDS, PREFIX, PHASES, parse, summarize


def row(epoch=8, ready=1, tables=200, nodes=200, edges=238, phase_us=10):
    values = (epoch, tables, nodes, edges, ready, *([phase_us] * len(PHASES)))
    return PREFIX + " ".join(f"{key}={value}" for key, value in zip(FIELDS, values)) + "\n"


class FrameTimingTest(unittest.TestCase):
    def test_unready_and_changed_owner_are_not_mixed(self):
        summary = summarize(parse([
            "unrelated app log\n",
            row(ready=0, nodes=0),
            row(phase_us=100),
            row(phase_us=10),
            row(phase_us=30),
            row(epoch=9, phase_us=80),
        ]))
        self.assertEqual(summary["unreadySamples"], 1)
        first, reopened = summary["readyGroups"]
        self.assertEqual(first["epoch"], 8)
        self.assertEqual(first["firstReadyUs"]["catalog_dto_us"], 100)
        self.assertEqual(first["laterReadySamples"], 2)
        self.assertEqual(first["laterReadyUs"]["canvas_el_us"],
                         {"p50": 20, "p95": 30, "max": 30})
        self.assertEqual(first["laterReadyTotalUs"],
                         {"p50": 120, "p95": 180, "max": 180})
        self.assertEqual(reopened["epoch"], 9)
        self.assertEqual(reopened["laterReadySamples"], 0)
        self.assertNotIn("laterReadyUs", reopened)

    def test_failures_do_not_synthesize_samples(self):
        for invalid in (PREFIX + "epoch=8\n", row(ready=2)):
            with self.assertRaises(ValueError):
                list(parse([invalid]))
        with self.assertRaises(ValueError):
            summarize(parse([row(ready=0), "unrelated log\n"]))


if __name__ == "__main__":
    unittest.main()
