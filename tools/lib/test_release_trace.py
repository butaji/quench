"""Integration coverage for rss-maps.py's ptrace release trace."""
import csv
import io
import mmap
import platform
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parents[1]
RSS_MAPS = TOOLS / "rss-maps.py"
COLUMNS = ["event", "edge", "address", "length", "advice", "VmRSS_KiB",
           "VmHWM_KiB", "RssAnon_KiB", "RssFile_KiB", "RssShmem_KiB"]
SUPPORTED = sys.platform.startswith("linux") and platform.machine().lower() in ("x86_64", "amd64")


@unittest.skipUnless(SUPPORTED, "release tracing requires Linux x86-64 ptrace")
class ReleaseTraceIntegrationTests(unittest.TestCase):
    def run_trace(self, source, *options):
        with tempfile.TemporaryDirectory() as directory:
            program = Path(directory, "child.py")
            program.write_text(source)
            return subprocess.run([sys.executable, str(RSS_MAPS), "--release-trace", *options,
                                   sys.executable, str(program)], text=True,
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=30)

    def rows(self, result):
        self.assertTrue(result.stdout, result.stderr)
        reader = csv.DictReader(io.StringIO(result.stdout))
        self.assertEqual(reader.fieldnames, COLUMNS)
        return list(reader)

    def assert_exit_event(self, rows):
        self.assertTrue(any(row["event"] == "exit" and row["edge"] == "event" for row in rows), rows)

    def test_real_madvise_pair_releases_resident_pages(self):
        source = r'''import mmap, os, sys
region = mmap.mmap(-1, 16 * 1024 * 1024, flags=mmap.MAP_PRIVATE | mmap.MAP_ANONYMOUS,
                   prot=mmap.PROT_READ | mmap.PROT_WRITE)
for offset in range(0, len(region), os.sysconf("SC_PAGE_SIZE")):
    region[offset] = 65
region.madvise(mmap.MADV_DONTNEED)
print("child-stdout-marker")
print("child-stderr-marker", file=sys.stderr)
'''
        result = self.run_trace(source)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("child-stdout-marker", result.stderr)
        self.assertIn("child-stderr-marker", result.stderr)
        rows = self.rows(result)
        advice = str(mmap.MADV_DONTNEED)
        entries = [r for r in rows if (r["event"], r["edge"], r["length"], r["advice"])
                   == ("madvise", "entry", str(16 * 1024 * 1024), advice)]
        self.assertTrue(entries, rows)
        entry = entries[0]
        exits = [r for r in rows if r["event"] == "madvise" and r["edge"] == "exit"
                 and all(r[k] == entry[k] for k in ("address", "length", "advice"))]
        self.assertTrue(exits, rows)
        self.assertTrue(entry["address"].startswith("0x"), entry)
        self.assertTrue(any(int(entry[k]) > int(exits[0][k]) for k in ("VmRSS_KiB", "RssAnon_KiB")),
                        (entry, exits[0]))
        self.assert_exit_event(rows)

    def test_brk_has_zero_length_entry_and_exit(self):
        rows = self.rows(self.run_trace("pass\n"))
        for edge in ("entry", "exit"):
            self.assertTrue(any(r["event"] == "brk" and r["edge"] == edge and r["length"] == "0"
                                for r in rows), rows)
        self.assert_exit_event(rows)

    def test_output_boundaries_are_opt_in(self):
        source = "print('boundary-output')\n"
        default = self.rows(self.run_trace(source))
        output_rows = self.rows(self.run_trace(source, "--output-boundaries"))
        output_events = {"write", "writev", "exit_group"}
        self.assertFalse(any(row["event"] in output_events for row in default), default)
        self.assertTrue(any(row["event"] in {"write", "writev"} and row["edge"] == "entry"
                            for row in output_rows), output_rows)
        self.assertTrue(any(row["event"] == "exit_group" and row["edge"] == "entry"
                            for row in output_rows), output_rows)
        self.assert_exit_event(output_rows)

    def test_execv_child_exec_event_is_handled(self):
        source = '''import os, sys\nos.execv(sys.executable, [sys.executable, '-c', 'print(123)'])\n'''
        result = self.run_trace(source)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("123", result.stderr)
        self.assert_exit_event(self.rows(result))

    def test_nonzero_child_status_and_streams_are_preserved(self):
        source = '''import sys\nprint("failed-child-stdout")\nprint("failed-child-stderr", file=sys.stderr)\nsys.exit(7)\n'''
        result = self.run_trace(source)
        self.assertEqual(result.returncode, 7, result.stderr)
        self.assertIn("failed-child-stdout", result.stderr)
        self.assertIn("failed-child-stderr", result.stderr)
        self.assertIn("status 7", result.stderr)
        self.assert_exit_event(self.rows(result))
