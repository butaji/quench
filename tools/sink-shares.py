#!/usr/bin/env python3
"""Sink shares: each bench's callgrind self cost (Ir) bucketed into the runtime's cost families, so a
plan ranks its work by measured share. Usage: sink-shares.py QUENCH PROGRAM... [--mode --no-jit]."""
import argparse, os, re, subprocess, sys, tempfile

# First match wins; the order puts the specific families before the broad ones.
FAMILIES = [
    ("fallback", r"general_step|step_unlisted|run_row|general_iteration|call_form_step|run_call_record|"
                 r"materializ|general_cursor|return_through_pending|push_script_frame|activate_plain_frame|"
                 r"run_user_frame|return_into_caller|drive_lane|run_fast_lane|run_lane_frame"),
    ("host call", r"invoke_host_operation|quench_lua::stdlib|NativeContext|embedding_|call_native|host_"),
    ("closure", r"closure|environment|capture"),
    ("alloc+gc", r"malloc|_int_free|free$|cfree|realloc|alloc_|collect|mark_|sweep|trace_"),
    ("elements", r"element|array_|indexed"),
    ("fast rows", r"dispatch_fast::lane_frame|generated_row|operator_row|protocol_row|row_jump|target_test_row"),
    ("startup", r"_dl_|ld-linux|dl-|install|bootstrap|realm|intern"),
]


def shares(argv):
    with tempfile.NamedTemporaryFile(suffix=".cg") as out:
        subprocess.run(["valgrind", "--tool=callgrind", f"--callgrind-out-file={out.name}", *argv],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        text = subprocess.run(["callgrind_annotate", "--threshold=100", out.name],
                              capture_output=True, text=True).stdout
    total, buckets = 0, {name: 0 for name, _ in FAMILIES} | {"other": 0}
    for line in text.splitlines():
        m = re.match(r"\s*([\d,]+) \(\s*[\d.]+%\)\s+(.*)", line)
        if not m:
            continue
        ir, name = int(m.group(1).replace(",", "")), m.group(2)
        if "PROGRAM TOTALS" in name:
            total = ir
            continue
        family = next((f for f, pattern in FAMILIES if re.search(pattern, name)), "other")
        buckets[family] += ir
    return total, buckets


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("quench")
    ap.add_argument("programs", nargs="+")
    ap.add_argument("--mode", default="--no-jit")
    a = ap.parse_args()
    names = [f for f, _ in FAMILIES] + ["other"]
    print("| bench | Ir | " + " | ".join(names) + " |")
    print("|---|---:|" + "---:|" * len(names))
    for program in a.programs:
        total, buckets = shares([a.quench, a.mode, program])
        cells = " | ".join(f"{100 * buckets[n] / max(total, 1):.0f}%" for n in names)
        print(f"| {os.path.basename(program)} | {total:,} | {cells} |")


if __name__ == "__main__":
    sys.exit(main())
