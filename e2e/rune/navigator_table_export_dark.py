"""Headless Dark parity checks for the Native Navigator table export dialog."""

import argparse
from pathlib import Path
import unittest

import run as native_runner
from run import NativeJourneys


class NativeR34Dark(NativeJourneys):
    table_export_theme = "dark"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--artifacts", type=Path)
    parsed, remaining = parser.parse_known_args()
    native_runner.BINARY = parsed.binary.resolve(strict=True)
    native_runner.ARTIFACTS = parsed.artifacts.resolve() if parsed.artifacts else None
    unittest.main(argv=[__file__, *remaining], verbosity=2)
