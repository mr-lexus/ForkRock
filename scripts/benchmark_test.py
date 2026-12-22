"""Regression checks for the acceptance harness. Never start a real terminal."""
from pathlib import Path
import queue
import runpy
import unittest

Terminal = runpy.run_path(str(Path(__file__).with_name("benchmark.py")))["Terminal"]


class Measurements(unittest.TestCase):
    def setUp(self):
        self.screen = Terminal.__new__(Terminal)
        self.screen.chunks = queue.Queue()
        self.screen.window_start = None

    def test_coalesced_frame_and_diff(self):
        self.screen.chunks.put((11.25, b"\x1b[32medited-000010\x1b[0m NORMAL"))
        self.assertEqual(self.screen.until(b"NORMAL", 11.0), .25)
        self.assertEqual(self.screen.until(b"edited-000010", 11.0), .25)
        with self.assertRaises(TimeoutError):
            self.screen.until(b"edited-000010", 11.5, timeout=0)

    def test_partial_marker_and_distinct_times(self):
        self.screen.chunks.put((5.25, b"observed.txt fresh-fi"))
        self.screen.chunks.put((5.5, b"le-001"))
        self.assertEqual(self.screen.until(b"observed.txt", 5.0), .25)
        self.assertEqual(self.screen.until(b"fresh-file-001", 5.0), .5)


if __name__ == "__main__":
    unittest.main()
