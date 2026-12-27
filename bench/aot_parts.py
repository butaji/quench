"""Attribute sealed ARM64 text to ordered printer parts without guessing between clones."""
import os
import struct


def records(data):
    pos = 0

    def number():
        nonlocal pos
        value = 0
        for shift in range(0, 64, 7):
            if pos == len(data):
                break
            byte = data[pos]
            pos += 1
            value |= (byte & 127) << shift
            if value.bit_length() > 64:
                break
            if byte < 128:
                return value
        raise ValueError("Invalid printer part integer")

    while pos < len(data):
        yield number(), number(), [number() for _ in range(number())]


def unchanged(body, sites):
    """Ranges outside relocation fields rewritten by cut.qc."""
    end = 0
    for site in sorted(sites):
        start, kind = site >> 5, site & 3
        if not end <= start <= len(body) - 4:
            raise ValueError("Invalid relocation offset")
        if start > end:
            yield end, body[end:start]
        pair = kind == 0 and body[start + 3] & 159 == 144
        end = start + (8 if kind == 1 or pair else 4)
    if end > len(body):
        raise ValueError("Truncated relocation")
    if end < len(body):
        yield end, body[end:]


def placements(raw, sealed, rows):
    # fns-placed! preserves order and aligns each kept part after the shim.
    # cut-index.qc SHIM-BYTES. The apply offset at bytes 4..7 is relocated.
    shim = 144
    if len(sealed) < shim or raw[:4] != sealed[:4] or raw[8:shim] != sealed[8:shim]:
        raise ValueError("Unexpected code shim")
    reachable = {shim: -1}
    edges = []
    end = shim
    for index, (start, size, sites) in enumerate(rows):
        if not size or start < end or start + size > len(raw):
            raise ValueError("Invalid printer part extent")
        end = start + size
        spans = list(unchanged(raw[start:end], sites))
        # Omissions leave the cursor unchanged. Store only the advancing edges.
        matches = {}
        for previous in reachable:
            dest = (previous + 7) & -8
            if dest + size <= len(sealed) and all(sealed.startswith(b, dest + i) for i, b in spans):
                matches[previous] = dest + size
        edges.append(matches)
        for cursor in matches.values():
            reachable.setdefault(cursor, index)
    if len(sealed) not in reachable:
        raise ValueError("No complete part layout matches sealed text")
    # Trace back all complete layouts, including indistinguishable functions.
    possible = {len(sealed)}
    result = []
    for index in reversed(range(len(rows))):
        size = rows[index][1]
        kept = {p: q for p, q in edges[index].items() if q in possible}
        # A skip requires a prefix reaching this cursor before the current part.
        possible = {q for q in possible if reachable[q] < index}
        result.append((sorted({q - size for q in kept.values()}), bool(possible)))
        possible.update(kept)
    return reversed(result)


def inventory(dest):
    page = os.sysconf("SC_PAGE_SIZE")

    def code(name):
        image = (dest / name).read_bytes()
        _, _, size, _, _, base = struct.unpack_from("<6Q", image)
        if page + size > len(image):
            raise ValueError("Truncated native image")
        return base, image[page:page + size]

    base, raw = code("whole.raw")
    _, sealed = code("whole.img")
    names = {int(words[0], 16) - base: words[1]
             for words in map(str.split, (dest / "whole.raw.map").read_text().splitlines())
             if len(words) == 2}
    rows = list(records((dest / "whole.raw.parts").read_bytes()))
    return [dict(name=names.get(start, names.get(start + 8)), raw=start, size=size,
                 relocations=len(sites), sealed_offsets=offsets, may_be_removed=skip)
            for (start, size, sites), (offsets, skip) in zip(rows, placements(raw, sealed, rows))]
