"""First entries in a fixed image partition one Lackey trace into disjoint intervals."""
from collections import Counter, defaultdict
import csv
import sys


ENTRY = {
    "main": "main",
    "quench_pages_registered": "pages_registered",
    "quench_entry_compiled": "entry_compiled",
    "quench_realm_built": "realm_built",
    "quench_boot_done": "boot_done",
    "quench_lua::compiler::compile_chunk": "compile_chunk",
    "<quench_wasm::Engine>::compile_wat": "compile_wat",
    "<quench_wasm::Module>::lower_shared_module_for": "lower_wasm",
    "<quench_runtime::vm::Vm>::general_cursor": "general_cursor",
    "<quench_runtime::compile::Engine>::compile_source": "compile_source",
    "quench_program_prepared": "program_prepared",
    "<quench_runtime::vm::Vm>::run_main": "run_main",
    "quench_runtime_engine::dispatch_fast::lane_view_derivation::derive_lane_view": "derive_lane_view",
}


class StartupTrace:
    def __init__(self):
        self.markers = {}
        self.seen = set()
        self.boundaries = [("start", 0, 0)]
        self.instructions = 0
        self.accesses = defaultdict(Counter)

    def symbol(self, address, name):
        if name in ENTRY:
            self.markers[address] = ENTRY[name]
        elif name.endswith(" as quench_runtime::host::interface::Host>::initialize"):
            self.markers[address] = "host_init"
        elif "::generated_row::<" in name:
            self.markers[address] = "generated_row"

    def instruction(self, pc, pages):
        label = self.markers.get(pc)
        if label and label not in self.seen:
            self.seen.add(label)
            self.boundaries.append((label, self.instructions, pages))
        self.instructions += 1

    def reference(self, page, mask):
        """Attribute each byte to every phase that actually uses it."""
        label = self.boundaries[-1][0]
        self.accesses[label][page] |= mask

    def intervals(self, pages, image):
        # First references preserve insertion order, including pages outside the executable.
        order = list(pages)
        modes = {page: mode for mode, group in image.items() for page in group}
        end = ("exit", self.instructions, len(order))
        for (start, ir, lo), (stop, total, hi) in zip(self.boundaries, self.boundaries[1:] + [end]):
            counts = Counter(modes.get(page) for page in order[lo:hi])
            yield [start, stop, total - ir, *(counts[mode] for mode in sorted(image))]

    def require_markers(self):
        if not self.seen:
            sys.exit("No startup symbols executed. Use a symbolized Quench binary.")
        if "program_prepared" not in self.seen:
            print("Warning: quench_program_prepared marker not observed; trace may not prepare a program.",
                  file=sys.stderr)

    def write(self, pages, image):
        self.require_markers()
        writer = csv.writer(sys.stdout, lineterminator="\n")
        writer.writerow(["from_marker", "next_marker", "instructions",
                         *(f"first_pages_{mode}" for mode in sorted(image))])
        writer.writerows(self.intervals(pages, image))
