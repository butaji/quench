use super::*;

pub fn stitch(
    function: &Function,
    params: usize,
    returns: bool,
    world: &World<'_>,
) -> Option<Vec<u8>> {
    stitch_naming(function, params, returns, world, &|_| false).map(|(code, _)| code)
}

/// `stitch`, with the code offset and hole value of every absolute word whose value `symbolic` names (an
/// image's symbol, which its World gave as that value): the words a loader fills (`aot_image::wasm`).
pub fn stitch_naming(
    function: &Function,
    params: usize,
    returns: bool,
    world: &World<'_>,
    symbolic: &dyn Fn(u64) -> bool,
) -> Option<(Vec<u8>, Vec<(usize, u64)>)> {
    let instructions = instructions_of(function);
    let planned = plan_rows(&instructions, returns, world)?;
    let (flat, first) = flatten_rows(planned);
    // Control never runs past the last row: it leaves.
    if !flat
        .last()
        .is_some_and(|last| last.stencil.starts_with("leave_"))
    {
        return None;
    }
    let stencils = stencils_of(&flat)?;
    let placed = place_rows(&flat, &stencils, &first);
    let trap = stitcher::library("leave_wasm_trap")?;
    let (entry, entry_holes) = entry_frame(function, params, &instructions, world)?;
    // Every row's exit is the trap leave, the routine behind the entry.
    let (code, routines, _) = stitcher::stitch_behind(
        (&entry, &entry_holes),
        &[&trap],
        &placed,
        Behind::External(stitcher::Routine(0)),
    )
    .ok()?;
    // The rows follow the entry and the trap routine (`stitch_behind`).
    let rows_at = routines
        .last()
        .map_or(entry.code.len(), |at| at + trap.code.len());
    let named = named_fields(&placed, &flat, rows_at, symbolic)?;
    Some((code, named))
}

/// The instructions of `function`, widened from its packed code.
pub(super) fn instructions_of(function: &Function) -> Vec<WideInstruction> {
    function
        .code
        .iter()
        .map(|packed| function.widened(*packed))
        .collect()
}

/// The stencil of each row of `flat`, or `None` where a row names no library stencil.
pub(super) fn stencils_of(flat: &[Planned]) -> Option<Vec<Stencil>> {
    flat.iter()
        .map(|planned| stitcher::library(planned.stencil))
        .collect::<Option<_>>()
}

/// The entry stencil of `function`'s frame and its holes: the parameters, the registers past
/// them (zeroed, with a v128 local's vector area), and the frame's size.
pub(super) fn entry_frame(
    function: &Function,
    params: usize,
    instructions: &[WideInstruction],
    world: &World<'_>,
) -> Option<(Stencil, [u64; HOLES])> {
    // The parameters follow the instance bindings (`Function::parameter_registers`).
    let first_parameter = function.parameter_registers?;
    let past_parameters = u64::from(first_parameter.raw()) + params as u64;
    let rest = u64::from(function.registers).checked_sub(past_parameters)?;
    let vectors = wasm_stitch_simd::uses_vectors(instructions, world);
    // A v128 local starts as zero like any other: the vector area follows the registers, so the
    // entry's zeroing runs on through its two words per register.
    let rest = if vectors {
        rest + VECTOR_WORDS_PER_REGISTER * u64::from(function.registers)
    } else {
        rest
    };
    let entry = entry_stencil(params, rest)?;
    let entry_holes = padded_holes([
        wasm_stitch_simd::frame_bytes(function.registers, vectors),
        params as u64,
        rest,
        slot(first_parameter),
    ]);
    Some((entry, entry_holes))
}

/// The symbolic fields of the placed rows, each at its place in the code: `rows_at` plus its
/// offset, with the value the row's hole holds.
pub(super) fn named_fields(
    placed: &[Row<'_>],
    flat: &[Planned],
    rows_at: usize,
    symbolic: &dyn Fn(u64) -> bool,
) -> Option<Vec<(usize, u64)>> {
    let named = quench_bjit::absolute_symbolic_fields(placed, |row, hole| {
        flat[row]
            .holes
            .get(hole as usize)
            .is_some_and(|value| symbolic(*value))
    })?;
    Some(
        named
            .into_iter()
            .map(|field| {
                (
                    rows_at + field.offset,
                    flat[field.row].holes[field.hole as usize],
                )
            })
            .collect(),
    )
}

/// The rows of every instruction of `instructions`, planned and rooted (`plan`, `rooted`), or `None`
/// where one has none.
pub(super) fn plan_rows(
    instructions: &[WideInstruction],
    returns: bool,
    world: &World<'_>,
) -> Option<Vec<Vec<Planned>>> {
    let mut planned = Vec::with_capacity(instructions.len());
    for pc in 0..instructions.len() {
        let Some(rows) = plan(pc, instructions, returns, world) else {
            // `QUENCH_TRACE=wasm-jit` names the first instruction a function has no rows for.
            if quench_runtime::trace::Trace::WasmJit.on() {
                eprintln!(
                    "QUENCH_WASM_BJIT_REJECT pc={pc} op={:?}",
                    instructions[pc].op()
                );
            }
            return None;
        };
        planned.push(wasm_stitch_roots::rooted(
            pc,
            instructions[pc],
            rows,
            world,
        )?);
    }
    Some(planned)
}

/// The rows of all the instructions in one list, and the index of each instruction's first row
/// (and past the last). A row target becomes the row's index in the function.
pub(super) fn flatten_rows(planned: Vec<Vec<Planned>>) -> (Vec<Planned>, Vec<usize>) {
    // The first row of each instruction, and past the last.
    let mut first = Vec::with_capacity(planned.len() + 1);
    let mut rows = 0;
    for rows_of in &planned {
        first.push(rows);
        rows += rows_of.len();
    }
    first.push(rows);
    let flat: Vec<Planned> = planned
        .into_iter()
        .enumerate()
        .flat_map(|(pc, rows)| {
            let first = first[pc];
            rows.into_iter().map(move |mut planned| {
                // A row target becomes the row's index in the function.
                if let Some(Target::Row(row)) = planned.taken {
                    planned.taken = Some(Target::Row(first + row));
                }
                planned
            })
        })
        .collect();
    (flat, first)
}

/// The rows to stitch, each with its stencil and the row its target names (`row_index`).
pub(super) fn place_rows<'a>(
    flat: &'a [Planned],
    stencils: &'a [Stencil],
    first: &[usize],
) -> Vec<Row<'a>> {
    flat.iter()
        .zip(stencils)
        .map(|(planned, stencil)| Row {
            stencil,
            hole: &planned.holes,
            taken: planned.taken.map(|target| row_index(target, first)),
            cold: false,
        })
        .collect()
}

/// The index of the row `target` is, a row target already being one (`stitch`).
pub(super) fn row_index(target: Target, first: &[usize]) -> usize {
    match target {
        Target::Pc(pc) => first[pc],
        Target::Row(row) => row,
    }
}
