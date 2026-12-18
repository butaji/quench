"""Attribute traced image pages and modeled fault-around windows to PC owners."""
import collections
import functools


class WindowOwners:
    """Attribute accessed pages to PC symbols; unknown PCs coalesce as '?'."""

    def __init__(self, lookup):
        self.lookup = functools.lru_cache(maxsize=65536)(lookup)
        self.pc = None
        self.pages = collections.defaultdict(set)

    def instruction(self, pc, _pages):
        self.pc = pc

    def reference(self, page, _mask):
        owner = self.lookup(self.pc) if self.pc is not None else "?"
        self.pages[page].add(owner or "?")

    def write(self, writer, digest, image, neighbors):
        touched = {(mode, page): self.pages[page] for mode, pages in image.items()
                   for page in pages if page in self.pages}
        if not touched:
            raise ValueError("empty window-owner trace")
        writer.writerow(["sha256", "mapping", "instruction_symbol", "touched_pages",
                         "exclusive_pages", "window_pages", "exclusive_window_pages"])
        direct = self._owner_counts(touched)
        modeled = collections.defaultdict(set)
        for (mode, page), names in touched.items():
            for neighbor in neighbors(image, mode, page):
                modeled[mode, neighbor].update(names)
        windows = self._owner_counts(modeled)
        for key in sorted(direct):
            writer.writerow([digest, *key, *direct[key], *windows[key]])

    @staticmethod
    def _owner_counts(pages):
        counts = {}
        for (mode, _page), owners in pages.items():
            for owner in owners:
                touched, exclusive = counts.get((mode, owner), (0, 0))
                counts[mode, owner] = touched + 1, exclusive + (len(owners) == 1)
        return counts
