#!/usr/bin/env python3
"""The runtime's cost families, one table for the census tools: each tool selects its view.

A view is (flags, rows) with rows an ordered list of (family, regex). A function belongs to the first family whose
regex matches its name, else to OTHER. The views: "buckets" (aot-c-breakdown.py's Ir buckets, case-insensitive),
"families" (sink-shares.py's cost families) and "fallbacks" (slow-path-census.py's generic runtime steps, each
counted where it matches a call target).
"""
import functools
import re

OTHER = "other"
VIEWS = {
    "buckets": (re.I, [
        ("residue", r"dispatch_fast|interpret|lane_|bjit|base_region|osr_|stencil|run_nested|enter_published|bytecode"),
        ("typing", r"box|unbox|tag|nan_box|to_number|to_numeric|to_int32|to_uint32|to_primitive|to_string|to_boolean|is_number|is_int|is_double|is_smi|is_object|is_string|typeof|coerce|value_kind|kind_of|untag|check_type|guard"),
        ("gc", r"collect|mark|sweep|gc|barrier|remember|card|evacuat"),
        ("alloc", r"alloc|malloc|free|realloc|bump|slab|arena"),
        ("property/shape", r"shape|field|property|prototype|inline_cache|ic_|atom|lookup"),
        ("call/frame", r"call|frame|activation|invoke|apply|closure|return"),
        ("array/elements", r"array|element|dense|holes|typed"),
        ("string", r"string|str_|utf|rope|concat|char"),
        ("regexp", r"regex|regexp|matcher"),
        ("number/math", r"number|double|f64|int32|math|fmod|sqrt|pow|to_int|to_number"),
        ("libc", r"memcpy|memmove|memset|__libc|_dl_|strlen"),
        ("program", r"aot_|jsfn|js_fn|residual|image_fn|unit_"),
    ]),
    "families": (0, [
        ("fallback", r"general_step|step_unlisted|run_row|general_iteration|call_form_step|run_call_record|"
                     r"materializ|general_cursor|return_through_pending|push_script_frame|activate_plain_frame|"
                     r"run_user_frame|return_into_caller|drive_lane|run_fast_lane|run_lane_frame"),
        ("host call", r"invoke_host_operation|quench_lua::stdlib|NativeContext|embedding_|call_native|host_"),
        ("closure", r"closure|environment|capture"),
        ("alloc+gc", r"malloc|_int_free|free$|cfree|realloc|alloc_|collect|mark_|sweep|trace_"),
        ("elements", r"element|array_|indexed"),
        ("fast rows", r"dispatch_fast::lane_frame|generated_row|operator_row|protocol_row|row_jump|target_test_row"),
        ("startup", r"_dl_|ld-linux|dl-|install|bootstrap|realm|intern"),
    ]),
    "fallbacks": (0, [
        ("lane miss", r"miss_handlers::general_step(_in_lane)?('\d+)?$"),
        ("general step", r"<quench_runtime::vm::Vm>::step_unlisted('\d+)?$"),
        ("generic binary", r"<quench_runtime::vm::Vm>::binary_without_guest('\d+)?$"),
        ("boxed number", r"<quench_runtime::heap::heap_state::Heap>::alloc_in_new_slot('\d+)?$"),
    ]),
}


def names(view):
    """The family names of a view, in table order."""
    return [family for family, _ in VIEWS[view][1]]


@functools.lru_cache(maxsize=None)
def compiled(view):
    """The view's (family, compiled regex) rows, in table order."""
    flags, rows = VIEWS[view]
    return [(family, re.compile(rx, flags)) for family, rx in rows]


def family_of(view, name):
    """The first family of the view whose regex matches `name`, OTHER when none does."""
    return next((family for family, rx in compiled(view) if rx.search(name)), OTHER)
