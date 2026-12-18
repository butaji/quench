"""Integration tests for rss-maps.py's opt-in per-brk smaps snapshots."""
import csv
import io
import platform
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parents[1]
RSS_MAPS = TOOLS / "rss-maps.py"
MAP_COLUMNS = [
    "event", "ordinal", "mapping_start", "mapping_end", "permissions",
    "offset", "inode", "backing", "Rss_KiB", "Anonymous_KiB",
    "VmRSS_KiB", "RssFile_KiB",
]
TRACE_COLUMNS = [
    "event", "edge", "address", "length", "advice", "VmRSS_KiB",
    "VmHWM_KiB", "RssAnon_KiB", "RssFile_KiB", "RssShmem_KiB",
]
SUPPORTED = sys.platform.startswith("linux") and platform.machine().lower() in ("x86_64", "amd64")


@unittest.skipUnless(SUPPORTED, "release maps requires Linux x86-64 ptrace")
class ReleaseMapsIntegrationTests(unittest.TestCase):
    def run_mode(self, mode, source):
        with tempfile.TemporaryDirectory() as directory:
            program = Path(directory, "child.py")
            program.write_text(source)
            return subprocess.run(
                [sys.executable, str(RSS_MAPS), mode, sys.executable, str(program)],
                text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=30,
            )

    def map_rows(self, result):
        self.assertTrue(result.stdout, result.stderr)
        reader = csv.DictReader(io.StringIO(result.stdout))
        self.assertEqual(reader.fieldnames, MAP_COLUMNS)
        return list(reader)

    def assert_mapping_rows_valid(self, rows):
        groups = {}
        for row in rows:
            ordinal = int(row["ordinal"])
            groups.setdefault(ordinal, []).append(row)
            start = int(row["mapping_start"], 16)
            end = int(row["mapping_end"], 16)
            self.assertLess(start, end, row)
            self.assertRegex(row["permissions"], r"^[r-][w-][x-][ps]$")
            self.assertIn(row["backing"], ("file", "anon"))
            rss, anonymous = int(row["Rss_KiB"]), int(row["Anonymous_KiB"])
            self.assertGreaterEqual(rss, 0, row)
            self.assertGreaterEqual(anonymous, 0, row)
            self.assertLessEqual(anonymous, rss, row)
        return groups

    def assert_snapshot_accounting(self, groups):
        saw_anon_pages = False
        for ordinal, snapshot in groups.items():
            vm_rss = {int(row["VmRSS_KiB"]) for row in snapshot}
            rss_file = {int(row["RssFile_KiB"]) for row in snapshot}
            self.assertEqual(len(vm_rss), 1, ordinal)
            self.assertEqual(len(rss_file), 1, ordinal)
            mapped_rss = sum(int(row["Rss_KiB"]) for row in snapshot)
            tolerance = max(1024, next(iter(vm_rss)) // 5)
            self.assertLessEqual(abs(mapped_rss - next(iter(vm_rss))), tolerance,
                                 (ordinal, mapped_rss, vm_rss))
            self.assertLessEqual(next(iter(rss_file)), mapped_rss + tolerance, ordinal)
            saw_anon_pages |= any(int(row["Anonymous_KiB"]) > 0 for row in snapshot)
        self.assertTrue(saw_anon_pages)

    def test_brk_entry_snapshots_are_grouped_and_account_for_rss(self):
        source = '''
import ctypes
libc = ctypes.CDLL(None)
libc.syscall.restype = ctypes.c_void_p
data = bytearray(1024 * 1024)
for offset in range(0, len(data), 4096):
    data[offset] = 65
# Linux x86-64 SYS_brk is 12. Querying with zero records repeated, harmless
# brk entry snapshots without changing the process break.
libc.syscall(12, 0)
libc.syscall(12, 0)
print("release-maps-child-output")
'''
        result = self.run_mode("--release-maps", source)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("release-maps-child-output", result.stderr)
        rows = self.map_rows(result)
        self.assertTrue(rows)
        self.assertTrue(all(row["event"] == "brk" for row in rows))
        groups = self.assert_mapping_rows_valid(rows)
        ordinals = sorted(groups)
        self.assertGreaterEqual(len(ordinals), 2, ordinals)
        self.assertEqual(ordinals, list(range(1, ordinals[-1] + 1)))
        self.assert_snapshot_accounting(groups)

    def test_release_trace_default_schema_is_unchanged(self):
        result = self.run_mode("--release-trace", "print('release-trace-output')\n")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("release-trace-output", result.stderr)
        self.assertTrue(result.stdout, result.stderr)
        reader = csv.DictReader(io.StringIO(result.stdout))
        self.assertEqual(reader.fieldnames, TRACE_COLUMNS)
        self.assertTrue(list(reader))

    def test_nonzero_child_status_and_output_are_preserved(self):
        source = '''import sys
print("failed-maps-stdout")
print("failed-maps-stderr", file=sys.stderr)
sys.exit(7)
'''
        result = self.run_mode("--release-maps", source)
        self.assertEqual(result.returncode, 7, result.stderr)
        self.assertIn("failed-maps-stdout", result.stderr)
        self.assertIn("failed-maps-stderr", result.stderr)
        self.assertEqual(csv.DictReader(io.StringIO(result.stdout)).fieldnames, MAP_COLUMNS)
