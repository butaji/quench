//! Placing a Wasm program's code: each callable function's body and entry, in index order, and the
//! links between them.

use super::*;

/// The code placed in one memory region: the bytes, where each function's body and entry go, the
/// spans the perf map names, and the calls to link once every body is placed.
pub(super) struct CodeLayout {
    pub(super) bytes: Vec<u8>,
    pub(super) offsets: Vec<Option<usize>>,
    pub(super) spans: Vec<(usize, usize, usize)>,
    pub(super) entries: Vec<Option<usize>>,
    pub(super) calls: Vec<(usize, Call)>,
}

impl CodeLayout {
    /// An empty layout for `count` functions.
    #[quench_macros::test_visible]
    pub(super) fn new(count: usize) -> Self {
        Self {
            bytes: Vec::new(),
            offsets: vec![None; count],
            spans: Vec::new(),
            entries: vec![None; count],
            calls: Vec::new(),
        }
    }
}

/// Places every callable function's code, in index order, and records its offsets and entry. A
/// body's entry follows the body; under `--b-jit` the stitched rows are both.
pub(super) fn place_functions(
    layout: &mut CodeLayout,
    count: usize,
    root: Option<usize>,
    diagnostics_enabled: bool,
    plans: &[Option<Plan>],
    bodies: &mut [Option<(Vec<u8>, Vec<Call>, Vec<u8>)>],
    stitched: &mut [Option<Vec<u8>>],
    base_only: bool,
) -> Option<()> {
    for index in 0..count {
        if plans[index].is_none() {
            continue;
        }
        if base_only {
            // `--b-jit`: the stitched rows are the entry, and the table names them as the
            // body too (the same `WasmEntry` ABI, so indirect calls enter them directly).
            // A function whose stitch failed has no native entry: it runs in the interpreter.
            let Some(stitched) = stitched[index].take() else {
                continue;
            };
            place_stitched(layout, index, stitched, root, diagnostics_enabled)?;
            continue;
        }
        let body = bodies[index].take()?;
        place_body(layout, index, body, root, diagnostics_enabled)?;
    }
    Some(())
}

/// Places one function's stitched rows, which serve as both its body and its entry.
fn place_stitched(
    layout: &mut CodeLayout,
    index: usize,
    stitched: Vec<u8>,
    root: Option<usize>,
    diagnostics_enabled: bool,
) -> Option<()> {
    let stitched_projected_len = projected_code_len(layout.bytes.len(), stitched.len())?;
    if let Some(root) = root
        && stitched_projected_len > MAX_JIT_ROOT_CODE_BYTES
    {
        if diagnostics_enabled {
            eprintln!(
                "QUENCH_WASM_JIT_ROOT_REJECTION root={root} native-code-bytes={stitched_projected_len} limit={MAX_JIT_ROOT_CODE_BYTES}",
            );
        }
        return None;
    }
    let stitched_len = stitched.len();
    let offset = place_code(&mut layout.bytes, stitched);
    layout.offsets[index] = Some(offset);
    layout.spans.push((offset, stitched_len, index));
    layout.entries[index] = Some(offset);
    Some(())
}

/// Places one function's body, its calls to link later, and its entry after the body.
fn place_body(
    layout: &mut CodeLayout,
    index: usize,
    (body, function_calls, entry): (Vec<u8>, Vec<Call>, Vec<u8>),
    root: Option<usize>,
    diagnostics_enabled: bool,
) -> Option<()> {
    let body_projected_len = projected_code_len(layout.bytes.len(), body.len())?;
    if let Some(root) = root
        && body_projected_len > MAX_JIT_ROOT_CODE_BYTES
    {
        if diagnostics_enabled {
            eprintln!(
                "QUENCH_WASM_JIT_ROOT_REJECTION root={root} native-code-bytes={body_projected_len} limit={MAX_JIT_ROOT_CODE_BYTES}",
            );
        }
        return None;
    }
    let body_len = body.len();
    let offset = place_code(&mut layout.bytes, body);
    record_placed_body(layout, index, offset, body_len, function_calls);
    let entry_projected_len = projected_code_len(layout.bytes.len(), entry.len())?;
    if let Some(root) = root
        && entry_projected_len > MAX_JIT_ROOT_CODE_BYTES
    {
        if diagnostics_enabled {
            eprintln!(
                "QUENCH_WASM_JIT_ROOT_REJECTION root={root} native-code-bytes={entry_projected_len} limit={MAX_JIT_ROOT_CODE_BYTES}",
            );
        }
        return None;
    }
    let entry_offset = place_code(&mut layout.bytes, entry);
    layout.entries[index] = Some(entry_offset);
    Some(())
}

/// Records a placed body: its offset, its span, and the calls it makes at that offset.
fn record_placed_body(
    layout: &mut CodeLayout,
    index: usize,
    offset: usize,
    body_len: usize,
    function_calls: Vec<Call>,
) {
    layout.offsets[index] = Some(offset);
    layout.spans.push((offset, body_len, index));
    layout
        .calls
        .extend(function_calls.into_iter().map(|call| (offset, call)));
}

/// Appends one function's code at the next function alignment; returns its offset.
fn place_code(bytes: &mut Vec<u8>, code: Vec<u8>) -> usize {
    bytes.resize(bytes.len().next_multiple_of(FUNCTION_ALIGNMENT), 0);
    let offset = bytes.len();
    bytes.extend_from_slice(&code);
    offset
}

/// The length of `current` bytes, aligned, followed by `appended` bytes.
fn projected_code_len(current: usize, appended: usize) -> Option<usize> {
    current
        .checked_add(FUNCTION_ALIGNMENT - 1)
        .map(|aligned| aligned / FUNCTION_ALIGNMENT * FUNCTION_ALIGNMENT)?
        .checked_add(appended)
}

/// Links every placed call to its callee's offset.
pub(super) fn link_wasm_calls(layout: &mut CodeLayout) -> Option<()> {
    for (offset, call) in std::mem::take(&mut layout.calls) {
        link(
            &mut layout.bytes,
            offset,
            &call,
            layout.offsets[call.callee]?,
        )?;
    }
    Some(())
}
