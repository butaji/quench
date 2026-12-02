//! The element view a compiled body's loop arrays take (`lane_region::lower_body`'s `RegionPlan::views`), read from the
//! interpreter's element records: a typed array read in a loop holds its view, not a dense proof that leaves at every entry.
use quench_runtime::vm::Vm;
/// How many copies a register's chain is followed through before the walk stops.
const MAX_COPY_CHAIN: usize = 8;

/// The view a body's loop arrays take: the typed kind the element records of `function`'s own code were switched to
/// (`quickened_typed_kind`), else dense. A typed array read in a loop then holds its view, not a dense proof that leaves.
// HAND-WRITTEN [Operation ElementRead; Operation ElementWrite; dispatches per opcode or row]
// Why: matches the element access rows by hand to pick the views each body's element reads and writes use.
// Delete by: an element view query on the staged row (staged/element_rows.rs) should answer per row, replacing this lookup chain.
pub(crate) fn body_views(
    vm: &Vm,
    function: u32,
    unit: &super::lane_unit::Unit,
) -> quench_runtime::vm::engine_types::ElementViews {
    let view = vm
        .programs
        .views_in_lane(vm.active_program)
        .and_then(|views| views.get(function as usize))
        .and_then(quench_runtime::vm::program_store::derived_lane_view);
    let sites = unit
        .instructions
        .iter()
        .zip(&unit.origins)
        .filter_map(|(instruction, origin)| {
            match (crate::compiled::performed(instruction), origin) {
                (
                    Some(
                        quench_runtime::staged::Operation::ElementRead { .. }
                        | quench_runtime::staged::Operation::ElementWrite { .. },
                    ),
                    super::lane_unit::Origin::Caller(pc),
                ) => Some(*pc as usize),
                _ => None,
            }
        });
    view.and_then(|view| quickened_typed_kind(view, sites))
        .map_or(
            quench_runtime::vm::engine_types::ElementViews::Dense,
            |kind| quench_runtime::vm::engine_types::ElementViews::Typed(Some(kind)),
        )
}

/// The typed kind the element records of `view` at `pcs` were switched to (`requicken_typed`), where they agree: the
/// view a compiled body's loop arrays take (`lane_region::lower_body`). A record no run reached yet (a loop not entered
/// so far) names no kind. `None` where none is typed, or two kinds are.
fn quickened_typed_kind(
    view: &crate::dispatch_fast::LaneView,
    pcs: impl Iterator<Item = usize>,
) -> Option<quench_runtime::tier_surface::TypedArrayKind> {
    let mut kind = None;
    for pc in pcs {
        // SAFETY: `pc` names an instruction of `view`'s function, whose record it holds; a typed record's immediate is its kind.
        let record = unsafe { &*view.records.base().add(pc) };
        let Some(next) = (crate::dispatch_fast::is_typed_element_row(record.handler, true)
            || crate::dispatch_fast::is_typed_element_row(record.handler, false))
        .then(|| {
            quench_runtime::staged::typed_elements::native_kind_at(unsafe { record.operand.imm })
                .kind
        }) else {
            continue;
        };
        if kind.is_some_and(|kind| kind != next) {
            return None;
        }
        kind = Some(next);
    }
    kind
}

/// The element accesses of `unit` whose records in `function`'s own code were switched to a typed kind
/// (`requicken_typed`), each as an observed access (`facts::ObservedRead`) of that kind: a read is typed by the
/// kind's element type, so an Int32Array read defines an int32, not a Number the body converts at every use; a
/// write types nothing (`Type::ANY`). Either proves its view for that kind alone (`Observed::kind_at`). An access
/// of any other base leaves at the view's proof, and a read of any other element at its type's.
pub(crate) fn typed_reads(
    vm: &Vm,
    function: u32,
    unit: &super::lane_unit::Unit,
) -> Vec<super::facts::ObservedRead> {
    let Some(view) = vm
        .programs
        .views_in_lane(vm.active_program)
        .and_then(|views| views.get(function as usize))
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
    else {
        return Vec::new();
    };
    let observed: Vec<super::facts::ObservedRead> = unit
        .instructions
        .iter()
        .zip(&unit.origins)
        .enumerate()
        .filter_map(|(at, (instruction, origin))| typed_element_read(view, at, instruction, origin))
        .collect();
    same_array_accesses(unit, observed)
}

/// The observed typed element read at `at`, where the access is a typed element row of its caller's
/// record in `view`.
// HAND-WRITTEN [Operation ElementRead; Operation ElementWrite; dispatches per opcode or row]
// Why: matches ElementRead and ElementWrite to build a typed observed read from the caller record, deciding reads by opcode.
// Delete by: an element access query on the staged row (staged/element_rows.rs) gives reads and kind, so this match is removed.
fn typed_element_read(
    view: &quench_runtime::vm::engine_types::LaneView,
    at: usize,
    instruction: &quench_runtime::bytecode::WideInstruction,
    origin: &super::lane_unit::Origin,
) -> Option<super::facts::ObservedRead> {
    let super::lane_unit::Origin::Caller(pc) = origin else {
        return None;
    };
    let reads = match crate::compiled::performed(instruction) {
        Some(quench_runtime::staged::Operation::ElementRead { .. }) => true,
        Some(quench_runtime::staged::Operation::ElementWrite { .. }) => false,
        _ => return None,
    };
    // SAFETY: `pc` names an instruction of `view`'s function, whose record it holds; a typed record's immediate is its kind.
    let record = unsafe { &*view.records.base().add(*pc as usize) };
    crate::dispatch_fast::is_typed_element_row(record.handler, reads)
        .then(|| {
            quench_runtime::staged::typed_elements::native_kind_at(unsafe { record.operand.imm })
        })
        .map(|native| super::facts::ObservedRead {
            pc: at,
            ty: if reads {
                native.element_type()
            } else {
                quench_runtime::typed_ir::Type::ANY
            },
            kind: Some(native.kind),
        })
}

/// The registers a sole `Move` copied into, with the source each copies (a register written once).
// HAND-WRITTEN [Operation Move]
// Why: matches the Move operation by hand to map each copied register to its source for the lane unit.
// Delete by: a reads query on the staged Move row (staged/effects.rs) gives the copy source, replacing this match.
fn copy_sources(
    unit: &super::lane_unit::Unit,
) -> std::collections::HashMap<quench_runtime::bytecode::Register, quench_runtime::bytecode::Register>
{
    use quench_runtime::staged::Operation;
    let mut writes = std::collections::HashMap::<quench_runtime::bytecode::Register, usize>::new();
    for instruction in &unit.instructions {
        for register in instruction.written_registers() {
            *writes.entry(register).or_default() += 1;
        }
    }
    let mut copied = std::collections::HashMap::new();
    for instruction in &unit.instructions {
        if let Some(Operation::Move {
            destination,
            source,
        }) = crate::compiled::performed(*instruction)
        {
            if writes.get(&destination) == Some(&1) {
                copied.insert(destination, source);
            }
        }
    }
    copied
}

/// `register` followed back through its copies, at most `MAX_COPY_CHAIN` of them.
fn array_root(
    copied: &std::collections::HashMap<
        quench_runtime::bytecode::Register,
        quench_runtime::bytecode::Register,
    >,
    mut register: quench_runtime::bytecode::Register,
) -> quench_runtime::bytecode::Register {
    for _ in 0..MAX_COPY_CHAIN {
        match copied.get(&register) {
            Some(&source) => register = source,
            None => break,
        }
    }
    register
}

/// `observed` and, for each element access no record observed (code the interpreter never ran), the kind of an
/// observed access whose base is the same array: the same register, or one a `Move` copied it to and nothing else
/// writes. The kind is a fact of the array, not of the site: its access proves the view for that kind once (or takes
/// the view an earlier access kept, `Proofs::typed`) and leaves where the base is another value.
fn same_array_accesses(
    unit: &super::lane_unit::Unit,
    mut observed: Vec<super::facts::ObservedRead>,
) -> Vec<super::facts::ObservedRead> {
    // A register's array: the register a sole `Move` copied into it, followed back (each written once).
    let copied = copy_sources(unit);
    let root = |register| array_root(&copied, register);
    let kinds: Vec<(
        quench_runtime::bytecode::Register,
        quench_runtime::tier_surface::TypedArrayKind,
    )> = observed
        .iter()
        .filter_map(|read| Some((root(access_base(unit.instructions[read.pc])?.0), read.kind?)))
        .collect();
    let mut added = Vec::new();
    for (pc, instruction) in unit.instructions.iter().enumerate() {
        if observed.iter().any(|read| read.pc == pc) {
            continue;
        }
        let Some((base, reads)) = access_base(*instruction) else {
            continue;
        };
        let Some(kind) = shared_kind(&kinds, root(base)) else {
            continue;
        };
        if let Some(read) = kind_read(pc, reads, kind) {
            added.push(read);
        }
    }
    observed.extend(added);
    observed.sort_by_key(|read| read.pc);
    observed
}

/// The array an element access reads or writes, and whether it reads.
// HAND-WRITTEN [Operation ElementRead; Operation ElementWrite]
// Why: matches ElementRead and ElementWrite to pull out the array base and read flag, instead of asking the row.
// Delete by: a base query on the staged row (staged/element_rows.rs) returns the register and direction, replacing this match.
fn access_base(
    instruction: quench_runtime::bytecode::WideInstruction,
) -> Option<(quench_runtime::bytecode::Register, bool)> {
    use quench_runtime::staged::Operation;
    match crate::compiled::performed(instruction) {
        Some(Operation::ElementRead { base, .. }) => Some((base, true)),
        Some(Operation::ElementWrite { base, .. }) => Some((base, false)),
        _ => None,
    }
}

/// The element kind every known access of `base`'s array shares, if they share one.
fn shared_kind(
    kinds: &[(
        quench_runtime::bytecode::Register,
        quench_runtime::tier_surface::TypedArrayKind,
    )],
    base: quench_runtime::bytecode::Register,
) -> Option<quench_runtime::tier_surface::TypedArrayKind> {
    let mut same = kinds
        .iter()
        .filter(|(known, _)| *known == base)
        .map(|(_, kind)| *kind);
    let kind = same.next()?;
    if same.any(|other| other != kind) {
        return None;
    }
    Some(kind)
}

/// The read of the access at `pc` of element kind `kind`, where the kind has a native form.
fn kind_read(
    pc: usize,
    reads: bool,
    kind: quench_runtime::tier_surface::TypedArrayKind,
) -> Option<super::facts::ObservedRead> {
    let native = quench_runtime::staged::typed_elements::NativeKind::new(kind)?;
    Some(super::facts::ObservedRead {
        pc,
        ty: if reads {
            native.element_type()
        } else {
            quench_runtime::typed_ir::Type::ANY
        },
        kind: Some(kind),
    })
}
