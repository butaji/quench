#!/usr/bin/env python3
"""Compare matched CD primitives in JS, Lua and optionally Wasm with one C++ oracle per primitive."""
import argparse
import hashlib
import json
import sys
from pathlib import Path
from statistics import median

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools/lib"))
import board
import aot_metrics
import proc
import tiers

FIXTURES = ROOT / "quench-bench/primitives/cd"
MODES = ("--no-jit", "--b-jit", "--u-jit")
CAPACITY = ("vector_assign", "vector_init", "vector_method", "vector_lazy_init", "vector_child_load")
INCREMENTS = ("vector_increment", "vector_step", "vector_last", "vector_sibling", "vector_sibling_step", "vector_alloc_step", "vector_alloc_write", "vector_pair")
CHILD_PATHS = ("vector_child_advance", "vector_child_skip", "vector_child_dead_loop", "vector_child_call", "vector_child_chain", "vector_child_add")
ADVANCING = ("vector_advance", "vector_push", "vector_payload", "vector_guard", "vector_bound", "vector_guards", *CHILD_PATHS)
INDEXED = ("vector_index", "vector_slot", "vector_key", "vector_stored", "vector_child_write", *ADVANCING)
SCALE = {**dict.fromkeys(CAPACITY, 10), **dict.fromkeys(INCREMENTS, 2), "vector_pair": 12, **dict.fromkeys(INDEXED, 7), **dict.fromkeys(ADVANCING, 9)}
SIZE_READS = {"vector_size": 0, "vector_size_method": 0, "vector_size_update": 7, "vector_size_loop": 0, "vector_size_call": 0, "vector_size_store": 0, "vector_size_alloc": 0, "init_counter": 0, "vector_size_child": 7, "vector_size_limit": 0, "vector_size_index": 0, "vector_size_readback": 0}
LOOKUPS = {"vector_lookup": 2, "vector_lookup_index": 7, "vector_untouched": 1, "vector_allocator": 1, "vector_allocator_protected": 1, "vector_return": 1, "vector_literal": 1, "vector_first_alloc": 10, "vector_repeat_alloc": 10, **SIZE_READS}
INITIALIZATIONS = ("vector_first_alloc", "vector_repeat_alloc")
INDEX_VALUES = ("vector_key_write", "vector_argument_write", "vector_capacity_write", "vector_index_guard", "vector_nested_guard", "vector_dual_guard", "vector_cold_alloc")
OBSERVED_WRITES = ("vector_loop_alloc", "vector_first_write", "vector_bound_write", *INDEX_VALUES)
VECTORS = (*LOOKUPS, *OBSERVED_WRITES, "vector_own", "vector_storage", "vector_empty", *SCALE)
DOUBLED_CAPACITY = ("copy_factory_assigned", "copy_factory_step", "copy_factory_counter", "copy_factory_sibling", "copy_factory_outside", "copy_factory_published", "copy_factory_offset", "copy_factory_write", "copy_factory", "copy_limit_guard", "copy_last", "copy_offset", "copy_guard", "copy_counter", "copy_capacity")
BUFFER_CASES = (
    *DOUBLED_CAPACITY, "call_nested_read", "call_replace_advance", "call_write_advance", "call_copy_advance", "call_copy_append", "call_copy_readback", "call_copy_computed", "call_copy_record", "call_copy_assigned", "call_copy_reused", "call_counter_twice", "call_counter_guard", "call_counter_grow", "call_counter_three", "call_append_twice", "call_copy_twice", "call_copy_one", "call_seed_lookup", "call_seed_reader", "call_seed_checked", "call_seed_owner", "call_seed_nested", "call_seed_inside", "call_seed_linked", "call_seed_lazy", "call_seed_alternate", "call_seed_resize", "call_seed_sweep", "call_seed_latest", "call_seed_middle", "call_seed_interior", "call_seed_regrow", "call_seed_regrow_checked", "call_seed_regrow_last", "lexical_capture", "global_choice", "parse_choice", "init_child", "dispatch_child", "cache_membership", "cache_insert", "cache_publish", "prefix_miss", "prefix_hit", "prefix_key", "unused_formal", "callback_cell", "callback_pair", "callback_result", "callback_check", "callback_tail", "tree_key", "tree_identity", "tree_guarded_read", "tree_minimum", "tree_state", "literal_visit", "record_visit", "optional_key", "float_relay", "float_choice", "guard_order", "call_seed_literal", "call_seed_fields", "call_seed_guard", "call_seed_pair", "call_copy_seed", "call_copy_last", "call_counter_eight", "call_counter_nine", "call_unused_read", "call_fill", "call_copy", "call_copy_loop", "copy_factory_empty", "copy_factory_append", "copy_factory_observe", "copy_factory_first", "copy_factory_index", "copy_publish", "copy_owner_bound", "copy_nested", "copy_length",
    "copy_growth", "copy_fill", "first_fill", "copy_cell", "last_growth", "index_growth",
    "factory_growth", "counter_growth", "replace_storage", "initializer_read", "checked_growth",
)
TIMED = (*BUFFER_CASES, "xor", "guard", "field", "direct", "constant", "captured", "nested", *VECTORS)


def cases(stem, full=True):
    if stem in ("copy_factory_empty", "copy_factory_append", "copy_factory_observe"):
        return [((), "5\n"), (("run",), "7\n")]
    if stem in DOUBLED_CAPACITY:
        return [((), "6\n"), (("run",), "10\n")]
    if stem in ("first_fill", "copy_fill", "copy_factory_first"):
        return [((), "1\n"), (("run",), "1\n")]
    if stem in ("call_unused_read", "call_fill", "call_copy", "call_copy_loop"):
        return [((), "4\n"), (("run",), "6\n")]
    if stem == "call_counter_eight":
        return [((), "12\n"), (("run",), "14\n")]
    if stem == "call_counter_nine":
        return [((), "13\n"), (("run",), "15\n")]
    if stem == "call_counter_three":
        return [((), "7\n"), (("run",), "9\n")]
    if stem in ("call_counter_guard", "call_counter_grow", "call_append_twice", "call_copy_twice"):
        return [((), "6\n"), (("run",), "8\n")]
    if stem in ("call_seed_regrow_last", "lexical_capture", "global_choice", "parse_choice", "init_child", "dispatch_child", "cache_membership", "cache_insert", "cache_publish", "prefix_miss", "prefix_hit", "prefix_key", "unused_formal", "callback_cell", "callback_pair", "callback_result", "callback_check", "callback_tail", "tree_key", "tree_identity", "tree_guarded_read", "tree_minimum", "tree_state", "literal_visit", "record_visit", "optional_key", "float_relay", "float_choice", "guard_order"):
        return [((), "24\n"), (("run",), "26\n")]
    if stem in ("call_copy_last", "call_seed_latest", "call_seed_middle", "call_seed_interior", "call_seed_regrow", "call_seed_regrow_checked"):
        return [((), "22\n"), (("run",), "24\n")]
    if stem in ("call_copy_computed", "call_copy_one", "call_seed_lookup", "call_seed_reader", "call_seed_checked", "call_seed_owner", "call_seed_nested", "call_seed_inside", "call_seed_linked", "call_seed_lazy", "call_seed_alternate", "call_seed_resize", "call_seed_sweep", "call_seed_literal", "call_seed_fields", "call_seed_guard", "call_seed_pair", "call_copy_seed"):
        return [((), "20\n"), (("run",), "22\n")]
    if stem == "call_copy_readback":
        return [((), "17\n"), (("run",), "17\n")]
    if stem in ("call_replace_advance", "call_write_advance", "call_copy_advance", "call_copy_append", "call_copy_record", "call_copy_assigned", "call_copy_reused", "call_counter_twice"):
        return [((), "5\n"), (("run",), "7\n")]
    if stem in ("call_nested_read", "copy_factory_index", "copy_cell", "copy_growth", "copy_publish", "copy_owner_bound", "copy_nested", "copy_length"):
        return [((), "3\n"), (("run",), "5\n")]
    if stem == "last_growth":
        return [((), "11\n"), (("run",), "21\n")]
    if stem in ("index_growth", "factory_growth", "counter_growth"):
        return [((), "20\n"), (("run",), "40\n")]
    if stem == "replace_storage":
        return [((), "40\n"), (("run",), "24\n")]
    if stem == "initializer_read":
        return [((), "10\n"), (("run",), "11\n")]
    if stem == "checked_growth":
        return [((), "1280\n"), (("run",), "1536\n")]
    if stem in INDEX_VALUES:
        return [(args, f"{int(n) & 255}\n") for args, n in cases("vector_storage", full)]
    if stem in OBSERVED_WRITES:
        return [(args, "7\n" if args else "0\n") for args, _ in cases("vector_storage", full)]
    if stem in LOOKUPS:
        offset = LOOKUPS[stem]
        return [(args, "0\n" if stem == "vector_size_child" and not args else f"{int(value) + offset}\n")
                for args, value in cases("vector_storage", full)]
    if stem in SCALE:
        scale = SCALE[stem]
        return [(args, f"{scale * int(count)}\n") for args, count in cases("vector_storage", full)]
    if stem in VECTORS:
        return [((), "0\n"), (("run",), "18000\n" if full else "18\n"), (("run", "alt"), "9\n")]
    if stem == "nested":
        # Each fresh receiver contributes (n-i)+(n+i) on three calls.
        rounds = 18000 if full else 18
        return [(args, f"{3 * n * (n + 1)}\n") for args, n in (
            (("run", "empty"), 0), (("run", "full", "rounds"), rounds), ((), 3), (("run",), 9))]
    if stem == "xor":
        scores = (0, 2000000, 999999) if full else (0, 2000, 999)
    else:
        scores = (0, 1000003, 1) if full else (0, 1003, 1)
    return [(args, f"{score}\n") for args, score in zip(((), ("run",), ("run", "alt")), scores, strict=True)]


FORBIDDEN = ("engine_linked", "jit", "bytecode_interpreter", "source_compilation")


def checked(cmd, expected="", peak=False):
    result = proc.run(cmd, env=board.CLEAN_ENV, peak=peak, timeout=600)
    if result.status or result.out != expected or result.err:
        raise RuntimeError((cmd, expected, result))
    return result


# Only argument input, integer output and site storage are needed by these loops.
SUPPORT = {"quench_argument_string", "quench_line_end", "quench_line_integer", "quench_sites"}


def check_image(source, report):
    if (report["execution_mode"] != "residual" or report["residual"]["status"] != "image"
            or any(report.get(key) is not False for key in FORBIDDEN)):
        raise RuntimeError((source, "failed pure image check"))
    functions = report["residual"]["compiled"]["functions"]
    symbols = {f["symbol"] for f in functions}
    missing = {call for f in functions for call in f["residual_calls"]} - symbols
    allowed = SUPPORT
    if source.suffix == ".wasm":
        # A process calls its sole exported scalar body directly.
        allowed = allowed | {"quench_string_value_number"}
        if reachable_edges(report) != 1 or len(symbols) != 2:
            raise RuntimeError((source, "unexpected Wasm call graph"))
    elif source.stem in CONTROLS or source.stem in (*BUFFER_CASES, "nested", *VECTORS):
        # A fresh receiver used only for its own scalar field needs no runtime storage.
        if source.stem in (*OBSERVED_WRITES, "vector_return", "vector_literal", *SIZE_READS):
            # A record crossing the constructor's return may need a home.
            # Only the single constructor edge may remain.
            if reachable_edges(report) > 1:
                raise RuntimeError((source, "unexpected calls beyond the constructor"))
            allowed = allowed | {"quench_arena_allocate"}
        elif source.stem in VECTORS:
            if reachable_edges(report):
                raise RuntimeError((source, "unexpected residual constructor call"))
        else:
            allowed = allowed | {"quench_arena_allocate"}
        if source.suffix == ".js":
            allowed = allowed | {"quench_line_number"}
    if source.stem in ("callback_check", "callback_tail") and source.suffix in (".js", ".lua"):
        # Both twins explicitly throw if the callback did not update the record.
        allowed = allowed | {"quench_throw"}
    extra = {edge for f in functions for edge in f["support_edges"]} - allowed
    if "main" not in symbols or missing or extra:
        raise RuntimeError((source, "unexpected residual dependencies", missing, extra))


def reachable_edges(report):
    """Count distinct static call edges reachable from main, including cycles once."""
    functions = report["residual"]["compiled"]["functions"]
    graph = {f["symbol"]: set(f["residual_calls"]) for f in functions}
    pending, seen = ["main"], set()
    while pending:
        name = pending.pop()
        if name not in seen:
            seen.add(name)
            pending.extend(graph[name])
    return sum(len(graph[name]) for name in seen)


def build(q, stem, lang, image, directory=FIXTURES):
    source = directory / f"{stem}.{lang}"
    if lang == "cpp":
        return checked(["c++", "-O2", "-std=c++17", "-ffp-contract=off",
                        source, "-o", image]).seconds, None
    ok, seconds, _, reason = board.compile_image(q, source, str(image), board.CLEAN_ENV, static_source=True)
    report = json.loads(Path(str(image) + ".report.json").read_text())
    if report.get("status") == "refused" and not ok and not image.exists():
        return None, reason
    if reason or not ok:
        raise RuntimeError((source, reason, "failed pure image check"))
    check_image(source, report)
    return seconds, None


def short_source(work, stem, lang):
    # Scale iterations and both thresholds together for the interpreter and JIT smoke tests.
    source = FIXTURES / f"{stem}.{lang}"
    path = work / source.name
    text = source.read_text()
    if stem in ("nested", *VECTORS):
        text = text.replace("18000", "18")
    else:
        text = text.replace("2000000", "2000").replace("1000003", "1003").replace("999998", "998")
    path.write_text(text)
    return path


def verify_xor_remainders(q, work, images):
    """Exercise every tail length and nonzero seeds outside the timed samples."""
    for a, b, seed in ((1, 4, 0), (2, 7, 0), (3, 8, -17), (65536, 65537, -17), (65538, 65539, 29)):
        directory = work / f"tail-{a}"
        directory.mkdir()
        expected = []
        for bound in (0, a, b):
            total = seed
            for counter in range(1, bound + 1):
                total ^= counter
            expected.append(f"{total}\n")
        for lang in images:
            name = f"xor.{lang}"
            source = (FIXTURES / name).read_text()
            (directory / name).write_text(source.replace("2000000", str(a)).replace("999998", str(b))
                                          .replace("total = 0", f"total = {seed}"))
            image = directory / f"xor-{lang}"
            seconds, reason = build(q, "xor", lang, image, directory)
            if seconds is None:
                raise RuntimeError((image, reason))
            for args, result in zip(((), ("run",), ("run", "alt")), expected, strict=True):
                checked([image, *args], result)


def verify_guard_bounds(q, work, images, stem):
    """Cross the inclusive loop bound and strict guard in both orders."""
    for n, low, high, seed in ((7, 0, 1, -17), (8, 3, 4, 7), (9, 9, 10, -17),
                               (10, 11, 12, 0), (11, 7, 8, 29), (16, 15, 16, 0),
                               (65, 5, 62, -23), (32, 4, 48, 13),
                               (12, 7, 7, 3), (13, 8, 7, 5), (17, 0, 0, -9)):
        directory = work / f"{stem}-{n}"
        directory.mkdir()
        for lang in images:
            name = f"{stem}.{lang}"
            source = (FIXTURES / name).read_text()
            text = source.replace("2000000", str(n)).replace("999998", str(low)).replace("1000003", str(high))
            if stem == "constant":
                # test(i + offset) with a captured high has strict bound high - offset.
                offset = high - low
                text = text.replace("? 5 : 0", f"? ({offset}) : 0")
                text = text.replace("and 5 or 0", f"and ({offset}) or 0")
            text = text.replace("total = 0", f"total = {seed}").replace("total=0", f"total={seed}")
            (directory / name).write_text(text)
            image = directory / f"{stem}-{lang}"
            seconds, reason = build(q, stem, lang, image, directory)
            if seconds is None:
                raise RuntimeError((image, reason))
            for args, threshold in (((), high), (("run",), high), (("run", "alt"), low)):
                total = seed
                for i in range(1, n + 1 if args else 1):
                    if i < threshold:
                        total ^= i
                checked([image, *args], f"{total}\n")


def verify_nested(q, work, images):
    """Weight the first callback twice so a wrong forwarded index cannot cancel."""
    if "js" in images:
        # An empty JS string is false even though the argument exists.
        for args, n in ((("",), 3), (("run", "", "x"), 9), (("run", "x", ""), 0)):
            checked([images["js"], *args], f"{3 * n * (n + 1)}\n")
    directory = work / "nested-weighted"
    directory.mkdir()
    for lang in images:
        name = f"nested.{lang}"
        source = (FIXTURES / name).read_text()
        (directory / name).write_text(source.replace("18000", "37").replace("return a+b", "return a+a+b"))
        image = directory / f"nested-{lang}"
        seconds, reason = build(q, "nested", lang, image, directory)
        if seconds is None:
            raise RuntimeError((image, reason))
        for args, n in (((), 3), (("run",), 9), (("run", "empty"), 0), (("run", "full", "rounds"), 37)):
            checked([image, *args], f"{9 * n * (n - 1) // 2}\n")


def verify_elision(q, work, lang, stem, variants):
    """Compile at one path so embedded filenames cannot change the image."""
    directory = work / f"elision-{lang}"
    directory.mkdir()
    source = directory / f"{stem}.{lang}"
    hashes = {}
    for variant in variants:
        source.write_bytes((FIXTURES / f"{variant}.{lang}").read_bytes())
        image = directory / variant
        seconds, reason = build(q, stem, lang, image, directory)
        if seconds is None:
            raise RuntimeError((variant, lang, reason))
        hashes[variant] = hashlib.sha256(image.read_bytes()).hexdigest()
    if len(set(hashes.values())) != 1:
        raise RuntimeError(("equivalent composition changed the image", lang, hashes))


def verify_vector(q, work, images, stem):
    """Vary the accumulator register, sign and own value independently of the timed source."""
    for lang, local in (("js", "let"), ("lua", "local")):
        if lang not in images:
            continue
        if stem in CHILD_PATHS[2:]:
            verify_elision(q, work, lang, stem, CHILD_PATHS[:CHILD_PATHS.index(stem) + 1])
        elif stem in INITIALIZATIONS[1:]:
            verify_elision(q, work, lang, stem, INITIALIZATIONS)
        name = f"{stem}.{lang}"
        source = (FIXTURES / name).read_text()
        if stem in OBSERVED_WRITES:
            directory = work / f"{stem}-{lang}-rekey"
            directory.mkdir()
            changed = source.replace("] = 7", "] = 13")
            changed = changed.replace("last_idx: 1", "last_idx: 3").replace("last_idx = 1", "last_idx = 3")
            if stem == "vector_loop_alloc":
                changed = source.replace("n: 7", "n: 13").replace("n = 7", "n = 13")
            elif stem == "vector_first_write":
                changed = changed.replace("storage[1]", "storage[3]")
            else:
                # Keep the first key aligned with the inclusive loop start.
                changed = changed.replace("i = 1", "i = 3").replace("n > 0", "n > 2")
            (directory / name).write_text(changed)
            image = directory / "vector"
            seconds, reason = build(q, stem, lang, image, directory)
            if seconds is None:
                raise RuntimeError((image, reason))
            for args, expected in cases(stem):
                if stem not in INDEX_VALUES:
                    expected = "13\n" if args else "0\n"
                checked([image, *args], expected)
            continue
        values = [("shift", 1, 0), ("positive", 7, 13)]
        if stem in CAPACITY:
            values = [("shift", 1, 13), ("double", 2, 31)]
        if stem in INCREMENTS:
            values = [("shift", 1, 13), ("step", 5, 31)]
        if stem in INDEXED:
            values = [("shift", 1, 13), ("rekey", 3, 31)]
        if stem == "vector_empty":
            values = [("shift", 1, 13), ("present", 0, 31)]
        if stem in LOOKUPS:
            values = [("shift", 1, 13), ("negative", 1, -9)]
        if stem == "vector_own":
            values.extend([("zero", 0, 31), ("negative", -3, 15)])
        for case, own, seed in values:
            directory = work / f"{stem}-{lang}-{case}"
            directory.mkdir()
            padding = f"{local} pad = 2;\n" if case == "shift" else ""
            if stem in INITIALIZATIONS:
                key = "n: " if lang == "js" else "n = "
                text = padding + source.replace(key + "10}", key + str(LOOKUPS[stem] + seed) + "}")
            elif stem in ("vector_untouched", "vector_allocator", "vector_allocator_protected", "vector_return", "vector_literal", *SIZE_READS):
                prefix = "first_idx: " if stem in ("vector_literal", *SIZE_READS) and lang == "js" else "first_idx = "
                first = 1 - seed if stem in SIZE_READS else 1 + seed
                text = padding + source.replace(prefix + "1", f"{prefix}{first}")
            elif stem == "vector_lookup_index":
                text = padding + source.replace("storage[1]", "storage[4]").replace("] = 7", f"] = {7 + seed}")
            elif stem == "vector_lookup":
                text = padding + source.replace("last_idx = 1", f"last_idx = {1 + seed}")
            elif stem in CAPACITY:
                text = source.replace("10", str(10 * own))
            elif stem in INCREMENTS:
                # The index contributes two per iteration. Keep the mean
                # equal to own while exercising distinct initial and step values.
                delta = 2 if case == "step" else 0
                text = source.replace("last_idx = 1", f"last_idx = {own + delta}")
                text = text.replace("last_idx + 1", f"last_idx + {own - delta}")
                text = text.replace("last_idx = 2", f"last_idx = {2 * own}")
                if stem == "vector_pair":
                    text = text.replace("10}", f"{10 * own}}}")
            elif stem in INDEXED:
                key = 4 if case == "rekey" else 1
                stored = SCALE[stem] * own - (key + 1 if stem in ADVANCING else 0)
                text = source.replace("storage[1]", f"storage[{key}]").replace("] = 7", f"] = {stored}")
                text = text.replace("push(7)", f"push({stored})")
                text = text.replace("return 7", f"return {stored}")
                text = text.replace("return 5", f"return {stored - 2}")
                text = text.replace("last_idx: 1", f"last_idx: {key}").replace("last_idx = 1", f"last_idx = {key}")
            elif stem == "vector_empty":
                missing = "undefined" if lang == "js" else "nil"
                text = source.replace(f"storage = {missing}", "storage = 7") if not own else source
            elif stem == "vector_storage":
                ctor = "new Vector" if lang == "js" else "Vector.new"
                text = source.replace(f"{ctor}(1)", f"{ctor}({own})")
            else:
                text = source.replace("first_idx = 1", f"first_idx = {own}")
            text = text.replace(f"{local} total = 0", f"{padding}{local} total = {seed}")
            (directory / name).write_text(text)
            image = directory / "vector"
            seconds, reason = build(q, stem, lang, image, directory)
            if seconds is None:
                raise RuntimeError((image, reason))
            for args, count in cases(stem):
                value = 0 if stem == "vector_size_child" and not args else seed + own * int(count)
                checked([image, *args], f"{value}\n")


def verify(q, stem, images, work, full, modes):
    cpp = work / f"{stem}-short"
    if not full:
        checked(["c++", "-O2", "-std=c++17", short_source(work, stem, "cpp"), "-o", cpp])
        for lang in ("js", "lua"):
            short_source(work, stem, lang)
            if lang in images:
                image = work / f"{stem}-{lang}-short"
                seconds, reason = build(q, stem, lang, image, work)
                if seconds is None:
                    raise RuntimeError((image, "short image refused", reason))
    failures = []
    module = work / f"{stem}.wasm"
    for (args, expected), (_, oracle) in zip(cases(stem), cases(stem, full), strict=True):
        checked([images["cpp"], *args], expected)
        if module.exists():
            for mode in modes:
                checked([*tiers.guest_command(q, mode, module, "reduce"), *scalar_args(args)], expected)
        if "wasm" in images:
            checked([images["wasm"], *scalar_args(args)], expected)
        if not full:
            checked([cpp, *args], oracle)
        for lang in ("js", "lua"):
            source = FIXTURES / f"{stem}.{lang}" if full else work / f"{stem}.{lang}"
            for mode in modes:
                try:
                    checked([*tiers.guest_command(q, mode, source), *args], oracle)
                except RuntimeError as error:
                    failures.append(str(error))
                    print("runtime failed", error, file=sys.stderr)
            if lang in images:
                checked([images[lang], *args], expected)
                if not full:
                    checked([work / f"{stem}-{lang}-short", *args], oracle)
    if stem == "xor":
        verify_xor_remainders(q, work, images)
    if stem == "nested":
        verify_nested(q, work, images)
    if stem in VECTORS:
        verify_vector(q, work, images, stem)
    if stem in ("guard", "field", "direct", "constant", "captured"):
        verify_guard_bounds(q, work, images, stem)
    return failures


CONTROLS = {"optional": (33, 37), "choice": (1, 0)}


def verify_control(q, work, stem, expected_pair, modes):
    """Check repeated activations separately from the timed two-million-step loops."""
    admitted = True
    for lang in ("cpp", "js", "lua"):
        image = work / f"{stem}-{lang}"
        source = FIXTURES / f"{stem}.{lang}"
        seconds, reason = build(q, stem, lang, image)
        for args, score in zip(((), ("run",)), expected_pair, strict=True):
            expected = f"{score}\n"
            if lang != "cpp":
                for mode in modes:
                    checked([*tiers.guest_command(q, mode, source), *args], expected)
            if seconds is not None:
                checked([image, *args], expected)
        if seconds is None:
            print(stem, lang, "refused", reason, flush=True)
            admitted = False
        else:
            print(stem, lang, "verified", flush=True)
    return admitted


def compile_all(q, stem, work, samples):
    images, refused = {}, {}
    for i in range(aot_metrics.COUNTS["compile"]):
        for lang in rotate(list(samples), i):
            image = work / f"{stem}-{lang}-{i}"
            directory = work if lang == "wasm" else FIXTURES
            seconds, reason = build(q, stem, lang, image, directory)
            if i and (lang in refused) != (seconds is None):
                raise RuntimeError(f"inconsistent compile status for {stem}.{lang}")
            if seconds is None:
                refused[lang] = reason
            else:
                images[lang] = image
                samples[lang]["compile"].append(seconds)
    return images, refused


def rotate(items, i):
    at = i % len(items)
    return items[at:] + items[:at]


def scalar_args(args):
    """The Wasm export takes the lookup addend selected by argc in the other twins."""
    return [str({(): 0, ("run",): 18000, ("run", "alt"): 9}[args])]


def measure(q, stem, work, full, modes=MODES, wasm=None):
    languages = ["cpp", "js", "lua"]
    if wasm:
        (work / f"{stem}.wasm").write_bytes(wasm.read_bytes())
        languages.append("wasm")
    samples = {lang: {k: [] for k in ("compile", "startup", "rss", "runtime")}
               for lang in languages}
    sources = {lang: hashlib.sha256((wasm if lang == "wasm" else FIXTURES / f"{stem}.{lang}").read_bytes()).hexdigest()
               for lang in samples}
    images, refused = compile_all(q, stem, work, samples)
    failures = verify(q, stem, images, work, full, modes)
    for metric, count in aot_metrics.COUNTS.items():
        if metric == "compile":
            continue
        args, expected = cases(stem)[int(metric != "startup")]
        for i in range(count):
            for lang in rotate(list(images), i):
                fresh = board.fresh_copy(str(images[lang]), work)
                inputs = scalar_args(args) if lang == "wasm" else args
                run = checked([fresh, *inputs], expected, peak=metric == "rss")
                value = run.peak if metric == "rss" else run.seconds
                if not value or value <= 0:
                    raise RuntimeError(f"missing {metric} for {lang}")
                samples[lang][metric].append(value)
    metrics = {}
    for lang in languages[1:]:
        if lang in refused:
            print(stem, lang, "refused", refused[lang], flush=True)
            continue
        ratios = aot_metrics.ratios(aot_metrics.medians(samples[lang]), aot_metrics.medians(samples["cpp"]))
        report = json.loads(Path(str(images[lang]) + ".report.json").read_text())
        size = report["residual"]["compiled"]["code_bytes"]
        edges = reachable_edges(report)
        metrics[lang] = dict(ratios, code_bytes=size, reachable_edges=edges)
        print(stem, lang, *(f"{k}={v:.4f}x" for k, v in ratios.items()), f"code={size}B",
              f"reachable_edges={edges}", flush=True)
    return {"runtime_modes": modes, "runtime_failures": failures, "sources": sources, "full_runtime": full, "refused": refused,
            "metrics": metrics, "seconds_and_KiB": samples}


def compare(stem, old, new):
    if (old["sources"] != new["sources"] or old["full_runtime"] != new["full_runtime"]
            or tuple(old.get("runtime_modes", MODES)) != tuple(new["runtime_modes"])):
        raise ValueError(f"{stem} baseline used different sources or runtime checks")
    before, after = set(old["refused"]), set(new["refused"])
    if after - before:
        return f"{stem} regression: {sorted(after - before)}"
    if before - after == {"js", "lua"}:
        return f"{stem} both languages gained standalone coverage"
    if before - after:
        return f"{stem} one language gained standalone coverage: {sorted(before - after)}"
    changes = []
    for lang in ("js", "lua"):
        if lang in after:
            continue
        base = median(old["seconds_and_KiB"][lang]["runtime"])
        current = median(new["seconds_and_KiB"][lang]["runtime"])
        changes.append(f"{lang}={base / current:.4f}x")
    detail = " median speed vs baseline " + " ".join(changes) if changes else ""
    return f"{stem} standalone coverage unchanged{detail}"


def passes(result):
    return not result["runtime_failures"] and not result["refused"] and all(
        all(aot_metrics.score(m))
        for m in result["metrics"].values()
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("quench", type=Path)
    parser.add_argument("work", type=Path, help="new directory for images, reports and samples")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--aot-only", action="store_true", help="verify only standalone images against C++")
    mode.add_argument("--full-runtime", action="store_true", help="also use two million iterations in all runtime modes")
    parser.add_argument("--baseline", type=Path, help="samples.json from the previous binary")
    parser.add_argument("--primitive", choices=TIMED, help="measure one reduction in isolation")
    parser.add_argument("--wasm", type=Path, help="binary assembled from the selected scalar primitive's .wat")
    args = parser.parse_args()
    if args.wasm and args.primitive not in (*BUFFER_CASES, *LOOKUPS, *OBSERVED_WRITES):
        parser.error("--wasm requires a scalar --primitive")
    modes = () if args.aot_only else MODES
    baseline = json.loads(args.baseline.read_text()) if args.baseline else None
    image = board.BenchmarkImage(args.quench)
    image.require_combined_cli(no_jit=True)
    q = Path(image.path)
    cli = {"path": image.path, "sha256": image.sha256}
    args.work.mkdir(parents=True)
    # Generated .js twins inherit the same module semantics as their originals.
    module_type = json.loads((ROOT / "package.json").read_text())["type"]
    (args.work / "package.json").write_text(json.dumps({"type": module_type}))
    proc.launcher(args.work)
    results = {}
    for stem in ((args.primitive,) if args.primitive else TIMED):
        results[stem] = measure(q, stem, args.work, args.full_runtime or args.aot_only, modes, args.wasm)
        image.check()
        results[stem]["quench"] = cli
        if baseline and stem in baseline:
            print(compare(stem, baseline[stem], results[stem]))
        (args.work / "samples.json").write_text(json.dumps(results, indent=2))
    controls = [] if args.primitive else [verify_control(q, args.work, stem, scores, modes)
                for stem, scores in CONTROLS.items()]
    image.check()
    return int(not all(controls) or not all(map(passes, results.values())))


if __name__ == "__main__":
    sys.exit(main())
