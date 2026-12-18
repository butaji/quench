#!/usr/bin/env python3
"""Linux diagnostic: rss-maps.py [--copy-sweep | --accesses | --first-touch] PROGRAM [ARGS...]. Guest output goes to stderr.

Exit VmHWM can understate earlier RSS samples. Mapping totals are a separate snapshot just before exit.
Use the normal board for scores. This launcher also reads smaps while stopped.
--copy-sweep runs the original and three byte-identical copies in temporary
directories. Write granularity can affect resident file pages on Linux.
Use only with relocatable executables that can safely run four times.
--accesses runs a fixed-address ELF twice. Compare native exit RSS with
pages touched under Valgrind Lackey. Different runs can take different
paths. Both columns use the native mapping permissions at exit.
--first-touch uses the same two runs and emits one row per traced image
page in access order. The PC identifies the first instruction to access
the page, not the cause of a native page fault. Stripped symbols, gaps
and instructions outside the image are reported as ?. Requires GNU nm.
--startup PROGRAM [ARGS...] uses those same runs to partition the trace
at all recognized Quench symbols. The quench_program_prepared() marker
identifies the ProgramPrepared boundary; if absent, a warning is emitted
and other valid traces continue. Counts include the opening instruction
and exclude the next marker. Instructions include external libraries.
First pages count only the image, grouped by native exit permissions.
--startup-footprint uses the same boundaries but tracks every access.
Groups name the exact set of intervals sharing a byte, line or page.
An interval is named by its opening marker. A page shared across phases
may contain completely disjoint code or data within it.
--startup-lifetimes uses the same trace to model retirement at phase ends.
For each granularity, touched counts the interval's own references. Live
also includes units held across gaps until their last use. First and last
count newly needed and retiring units. These model a policy that never
refaults a traced image unit. They exclude external libraries and the heap.
--startup-windows reports modeled image pages covered by aligned virtual
64KiB windows using Linux v6.18 do_fault_around: x86-64 aligns the start
page, clamps it to the contiguous mapping start, then adds the window width.
The end is limited by the mapping and 512-page page-table boundaries. It
assumes every neighbor is eligible. This models potential fault-around, not
measured RSS or actual faults. Adjacent mappings with identical permissions
cannot reveal VMA boundaries.
--shared-pages PROGRAM LABEL ARGS... ::: LABEL ARGS... runs each case
natively and under Lackey, on one fixed-address image. Each CSV group
counts pages touched by exactly that set of cases. Union and common bytes
are distinct offsets touched by any and every member within those pages.
--shared-footprint takes the same cases and groups individual bytes,
64-byte lines and pages by the exact set of cases that access each unit.
At each scale, sum the rows containing a case for its total footprint.
These are traced accesses, not resident bytes or proof of shared behavior.
--shared-symbols takes the same cases and charges each traced image byte
to the containing image symbol. Symbols are attributed per exact case set.
--startup-symbols attributes each traced image byte to its containing image
symbol and exact set of startup phases. Sum rows containing a phase for its
distinct byte footprint. Instruction bytes outside symbols are reported as ?.
--release-trace samples VmRSS/HWM and anonymous/file/shmem RSS at release syscalls.
--release-maps samples each /proc/PID/smaps mapping at every child brk entry;
per-mapping RSS and Anonymous repeat process VmRSS/RssFile for reconciliation.
--window-owners attributes traced pages and modeled windows to the executing
instruction symbol, not the accessed target. Exclusive pages have one resolved
name; unknowns share ?. Modeled coverage does not predict reclaimed RSS.
"""
import bisect, collections, csv, functools, hashlib, operator
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
from lib.proc import LAUNCHER_C

PAGE = os.sysconf("SC_PAGE_SIZE")


def breakdown(lines, binary, image=None):
    totals = collections.Counter()
    for line in lines:
        if re.match(r"^[0-9a-f]+-", line):
            fields = line.split(None, 5)
            path = fields[5] if len(fields) == 6 else ""
            if not path or path.startswith("["):
                group = path or "anonymous"
            elif path == binary:
                group = "executable " + fields[1]
                if image is not None:
                    lo, hi = (int(addr, 16) for addr in fields[0].split("-"))
                    image[fields[1]].update(page_range(lo, hi - lo))
            else:
                group = path
        elif line.startswith("Rss:"):
            totals[group] += int(line.split()[1])
    return totals


def measure(launcher, peak, binary, argv, image=None):
    result = subprocess.run([launcher, peak, *argv], stdout=subprocess.PIPE, check=True)
    totals = breakdown(os.fsdecode(result.stdout).splitlines(), os.path.realpath(binary), image)
    high = int(peak.read_text())
    if not totals or high < 0:
        sys.exit("Could not read VmHWM and smaps at exit")
    return high, totals


def digest(path):
    with path.open("rb") as image:
        return hashlib.file_digest(image, "sha256").hexdigest()


def copy_sweep(launcher, peak, binary, args):
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(["sha256", "write_bytes", "peak_KiB", "exit_KiB",
                     "text_KiB", "readonly_KiB", "writable_KiB", "anonymous_KiB"])
    original = digest(binary)
    for block in (0, 4096, 65536, 1048576):
        with tempfile.TemporaryDirectory(dir=launcher.parent) as directory:
            image = binary
            if block:
                image = pathlib.Path(directory, binary.name)
                with binary.open("rb") as src, image.open("xb", buffering=0) as dst:
                    shutil.copyfileobj(src, dst, length=block)
                image.chmod(0o700)
                if digest(image) != original:
                    sys.exit("Image changed while copying")
            high, totals = measure(launcher, peak, image, [image, *args])
            pages = [totals["executable " + mode] for mode in ("r-xp", "r--p", "rw-p")]
            if not pages[0]:
                sys.exit("Expected a mapped executable")
            anon = sum(n for k, n in totals.items() if k == "anonymous" or k.startswith("["))
            writer.writerow([original, block or "original", high, sum(totals.values()), *pages, anon])


def page_range(address, size):
    return range(address // PAGE, (address + size + PAGE - 1) // PAGE) if size else range(0)


def first_references(trace, coverage=None, startup=None):
    """Retain one instruction and access per page, including straddling references."""
    pages = {}
    pc = None
    for line in trace:
        op = line[:3]
        if op not in (b"I  ", b" L ", b" M ", b" S "):
            continue
        address, size = line[3:].split(b",")
        address = int(address, 16)
        if op == b"I  ":
            pc = address
            if startup is not None:
                startup.instruction(pc, len(pages))
        for page in page_range(address, int(size)):
            if coverage is not None and page in coverage:
                start = max(0, address - page * PAGE)
                stop = min(PAGE, address + int(size) - page * PAGE)
                mask = ((1 << (stop - start)) - 1) << start
                if startup is not None:
                    startup.reference(page, mask)
                else:
                    coverage[page] |= mask
            if page not in pages:
                pages[page] = (pc, op.strip().decode(), max(address, page * PAGE))
    return pages


def symbol_ranges(binary):
    """Stream aliases too. A marker may share its address with another function."""
    with subprocess.Popen(["nm", "-nSC", binary], stdout=subprocess.PIPE,
                          text=True, errors="replace") as proc:
        for line in proc.stdout:
            parts = line.rstrip().split(None, 3)
            if len(parts) == 4 and parts[2] in {"T", "t", "W", "w", "R", "r", "D", "d", "B", "b"}:
                start, size = (int(v, 16) for v in parts[:2])
                yield start, size, parts[2], parts[3]
    if proc.returncode:
        sys.exit("Could not read image symbols")


def image_symbols(binary):
    """Index the longest range at each address."""
    symbols = {}
    for start, size, _, name in symbol_ranges(binary):
        if size > symbols.get(start, (0,))[0]:
            symbols[start] = (size, name)
    starts = sorted(symbols)

    def lookup(addr):
        index = bisect.bisect_right(starts, addr) - 1
        if index >= 0:
            start = starts[index]
            size, name = symbols[start]
            if addr < start + size:
                return name
        return "?"

    return lookup


def write_first_touch(writer, binary, image, pages):
    lookup = image_symbols(binary)
    modes = {page: mode for mode, group in image.items() for page in group}
    writer.writerow(["mapping", "page", "op", "pc", "instruction_symbol", "address", "target_symbol"])
    for page, (pc, op, address) in pages.items():
        if page in modes:
            writer.writerow([modes[page], hex(page * PAGE), op, hex(pc) if pc is not None else "",
                             lookup(pc) if pc is not None and pc // PAGE in modes else "?",
                             hex(address), lookup(address)])


def accessed_pages(argv, coverage=None, startup=None):
    """Stream Lackey's instruction and data references separately from guest output."""
    read, write = os.pipe()
    with os.fdopen(read, "rb") as trace:
        try:
            process = subprocess.Popen(
                ["valgrind", "--tool=lackey", "--trace-mem=yes", f"--log-fd={write}", *argv],
                pass_fds=(write,), stdout=sys.stderr,
            )
        finally:
            os.close(write)
        with process:
            pages = first_references(trace, coverage, startup)
        if process.returncode or not pages:
            sys.exit(f"Lackey trace failed (exit {process.returncode})")
    return pages


def require_fixed_image(binary):
    headers = subprocess.check_output(["readelf", "-hW", binary], env=dict(os.environ, LC_ALL="C"))
    if not re.search(rb"Type:\s+EXEC\b", headers):
        sys.exit("Tracing needs a fixed-address ELF executable")


def compare_accesses(launcher, peak, binary, argv, detail):
    require_fixed_image(binary)
    image = collections.defaultdict(set)
    high, totals = measure(launcher, peak, binary, argv, image)
    touched = accessed_pages(argv)
    writer = csv.writer(sys.stdout, lineterminator="\n")
    if detail:
        return write_first_touch(writer, binary, image, touched)
    writer.writerow(["peak_KiB", "exit_KiB", "mapping", "resident_KiB", "traced_KiB"])
    for mode in ("r-xp", "r--p", "rw-p"):
        traced = len(touched.keys() & image[mode]) * PAGE // 1024
        writer.writerow([high, sum(totals.values()), mode, totals["executable " + mode], traced])


def cases(args):
    result = {}
    while args:
        split = args.index(":::") if ":::" in args else len(args)
        label = args[0]
        if not re.fullmatch(r"[a-zA-Z0-9_-]+", label) or label in result:
            sys.exit("Each case needs a distinct alphanumeric label")
        if split == len(args) - 1:
            sys.exit("Missing case after :::")
        result[label] = args[1:split]
        args = args[split + 1:]
    if len(result) < 2:
        sys.exit("Expected at least two cases separated by :::")
    return result


def page_masks(traces):
    pages = collections.defaultdict(dict)
    for label, trace in traces.items():
        for page, mask in trace.items():
            if mask:
                pages[page][label] = mask
    return pages.items()


def page_groups(traces):
    groups = collections.defaultdict(collections.Counter)
    for (mode, _), masks in page_masks(traces):
        group = groups[mode, "+".join(masks)]
        group["pages"] += 1
        group["union"] += functools.reduce(operator.or_, masks.values()).bit_count()
        group["common"] += functools.reduce(operator.and_, masks.values()).bit_count()
    return groups


def partition_masks(masks):
    """Split only observed intersections, without enumerating all subsets of cases."""
    groups = {}
    for label, remaining in masks.items():
        for labels, previous in list(groups.items()):
            shared = previous & remaining
            if shared:
                remaining ^= shared
                groups[labels + "+" + label] = shared
                if shared == previous:
                    del groups[labels]
                else:
                    groups[labels] ^= shared
        if remaining:
            groups[label] = remaining
    return groups


def line_mask(mask):
    """One bit per aligned 64-byte line with any traced byte."""
    lines = 0
    while mask:
        index = ((mask & -mask).bit_length() - 1) // 64
        lines |= 1 << index
        mask &= ~(((1 << 64) - 1) << (64 * index))
    return lines


def footprint_groups(traces):
    counts = collections.Counter()
    for (mode, _), masks in page_masks(traces):
        counts[mode, PAGE, "+".join(masks)] += 1
        lines = {label: line_mask(mask) for label, mask in masks.items()}
        for size, units in ((1, masks), (64, lines)):
            for labels, bits in partition_masks(units).items():
                counts[mode, size, labels] += bits.bit_count()
    return counts


def window_neighbors(image, mode, page):
    """Yield image pages modeled in the fault-around window for one access."""
    window_pages = max(1, 65536 // PAGE)
    pte_pages = 512
    aligned = page - page % window_pages
    start = page
    while start > aligned and start - 1 in image[mode]:
        start -= 1
    end = min(start + window_pages, ((start // pte_pages) + 1) * pte_pages)
    for neighbor in range(start, end):
        if neighbor not in image[mode]:
            break
        yield neighbor


def window_groups(image, traces):
    """Model potential fault-around windows over contiguous same-mode image pages."""
    expanded = {label: {} for label in traces}
    for (mode, page), masks in page_masks(traces):
        for neighbor in window_neighbors(image, mode, page):
            for label in masks:
                expanded[label][mode, neighbor] = 1
    return collections.Counter((mode, PAGE, "+".join(masks))
                               for (mode, _), masks in page_masks(expanded))


def image_coverage(image):
    return {page: 0 for pages in image.values() for page in pages}


def mapped_accesses(image, coverage):
    return {(mode, page): coverage[page] for mode, pages in image.items()
            for page in pages if coverage.get(page)}


def write_footprint(writer, original, traces, column):
    writer.writerow(["sha256", "mapping", "unit_bytes", column, "units", "footprint_bytes"])
    for (mode, size, labels), count in sorted(footprint_groups(traces).items()):
        writer.writerow([original, mode, size, labels, count, size * count])


def write_symbols(writer, original, traces, column, binary):
    """Write distinct traced image bytes grouped by symbol and case or phase."""
    writer.writerow(["sha256", "mapping", column, "symbol", "footprint_bytes"])
    lookup = image_symbols(binary)
    for (mode, labels, symbol), count in sorted(symbol_footprint(traces, lookup).items()):
        writer.writerow([original, mode, labels, symbol, count])


def shared_pages(launcher, peak, binary, args, footprint=False, symbols=False):
    require_fixed_image(binary)
    original = digest(binary)
    traces = {}
    for label, arguments in cases(args).items():
        argv = [binary, *arguments]
        image = collections.defaultdict(set)
        measure(launcher, peak, binary, argv, image)
        coverage = image_coverage(image)
        accessed_pages(argv, coverage)
        if not any(coverage.values()) or digest(binary) != original:
            sys.exit("Missing image accesses or changed executable")
        traces[label] = mapped_accesses(image, coverage)
    writer = csv.writer(sys.stdout, lineterminator="\n")
    if symbols:
        return write_symbols(writer, original, traces, "cases", binary)
    if footprint:
        return write_footprint(writer, original, traces, "cases")
    writer.writerow(["sha256", "mapping", "cases", "pages", "page_KiB", "union_bytes", "common_bytes"])
    for (mode, labels), counts in sorted(page_groups(traces).items()):
        writer.writerow([original, mode, labels, counts["pages"], counts["pages"] * PAGE // 1024,
                         counts["union"], counts["common"]])


def symbol_footprint(traces, lookup):
    """Count distinct accessed bytes by mapping, exact cases, and symbol."""
    counts = collections.Counter()
    for (mode, page), masks in page_masks(traces):
        for labels, bits in partition_masks(masks).items():
            while bits:
                lowbit = bits & -bits
                offset = lowbit.bit_length() - 1
                counts[mode, labels, lookup(page * PAGE + offset)] += 1
                bits ^= lowbit
    return counts


def phase_lifetimes(labels, groups):
    """Charge an image unit once from first to last use, including idle intervals."""
    positions = {label: index for index, label in enumerate(labels)}
    rows = collections.defaultdict(lambda: [collections.Counter() for _ in labels])
    for (mode, size, phases), count in groups.items():
        indices = [positions[label] for label in phases.split("+")]
        timeline = rows[mode, size]
        amount = size * count
        timeline[min(indices)]["first"] += amount
        timeline[max(indices)]["last"] += amount
        for index in indices:
            timeline[index]["touched"] += amount
    for (mode, size), timeline in sorted(rows.items()):
        live = 0
        for label, row in zip(labels, timeline):
            live += row["first"]
            yield [label, mode, size, row["first"], row["touched"], live, row["last"]]
            live -= row["last"]


def startup_trace(launcher, peak, binary, argv, report):
    from lib.startup_trace import StartupTrace

    footprint = report != "--startup"
    require_fixed_image(binary)
    original = digest(binary) if footprint else None
    image = collections.defaultdict(set)
    measure(launcher, peak, binary, argv, image)
    if report == "--window-owners":
        from lib.window_owners import WindowOwners
        trace = WindowOwners(image_symbols(binary))
        accessed_pages(argv, coverage=image_coverage(image), startup=trace)
        if digest(binary) != original:
            sys.exit("Executable changed during trace")
        writer = csv.writer(sys.stdout, lineterminator="\n")
        return trace.write(writer, original, image, window_neighbors)
    trace = StartupTrace()
    for address, _, kind, name in symbol_ranges(binary):
        if kind in {"T", "t", "W", "w"}:
            trace.symbol(address, name)
    if not footprint:
        return trace.write(accessed_pages(argv, startup=trace), image)
    accessed_pages(argv, coverage=image_coverage(image), startup=trace)
    trace.require_markers()
    if digest(binary) != original or not trace.accesses:
        sys.exit("Missing image accesses or changed executable")
    traces = {label: mapped_accesses(image, masks) for label, masks in trace.accesses.items()}
    writer = csv.writer(sys.stdout, lineterminator="\n")
    if report == "--startup-symbols":
        return write_symbols(writer, original, traces, "phases", binary)
    if report == "--startup-footprint":
        return write_footprint(writer, original, traces, "phases")
    labels = [label for label, _, _ in trace.boundaries]
    writer.writerow(["sha256", "phase", "mapping", "unit_bytes", "first_bytes",
                     "touched_bytes", "live_bytes", "last_bytes"])
    groups = window_groups(image, traces) if report == "--startup-windows" else footprint_groups(traces)
    for row in phase_lifetimes(labels, groups):
        writer.writerow([original, *row])


def main(argv):
    if argv[:1] in (["--release-trace"], ["--release-maps"]):
        from lib.release_trace import release_trace
        raise SystemExit(release_trace(argv[1:], argv[0] == "--release-maps"))
    footprint = argv[:1] == ["--shared-footprint"]
    symbols = argv[:1] == ["--shared-symbols"]
    shared = footprint or symbols or argv[:1] == ["--shared-pages"]
    sweep = argv[:1] == ["--copy-sweep"]
    detail = argv[:1] == ["--first-touch"]
    accesses = detail or argv[:1] == ["--accesses"]
    report = argv[0] if argv else None
    startup = report in {"--startup", "--startup-footprint", "--startup-lifetimes",
                         "--startup-windows", "--startup-symbols", "--window-owners"}
    if shared or sweep or accesses or startup:
        argv = argv[1:]
    if not argv or not (binary := shutil.which(argv[0])):
        sys.exit(__doc__)
    with tempfile.TemporaryDirectory() as work:
        launcher = pathlib.Path(work, "maps")
        peak = pathlib.Path(work, "peak")
        subprocess.run(["cc", "-O2", "-DRSS_MAPS", "-x", "c", "-", "-o", launcher],
                       text=True, input=LAUNCHER_C, check=True)
        if startup:
            return startup_trace(launcher, peak, pathlib.Path(binary).resolve(), argv, report)
        if shared:
            return shared_pages(launcher, peak, pathlib.Path(binary).resolve(), argv[1:], footprint, symbols)
        if accesses:
            return compare_accesses(launcher, peak, binary, argv, detail)
        if sweep:
            return copy_sweep(launcher, peak, pathlib.Path(binary), argv[1:])
        high, totals = measure(launcher, peak, binary, argv)
        print(f"Peak {high} KiB, exit {sum(totals.values())} KiB")
        for name, size in totals.most_common():
            if size:
                print(f"{size:8} KiB  {name}")


if __name__ == "__main__":
    main(sys.argv[1:])
