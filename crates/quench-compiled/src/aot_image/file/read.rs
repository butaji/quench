use super::*;
use quench_edge::{LayoutId, ShapeId};
use crate::aot_image::unbound_callee;
use quench_rows::call_facts::{ArgFact, ExactShape};
use quench_runtime::bytecode::Register;

pub(super) fn read_labels(words: &mut Words<'_>) -> Result<Vec<(u32, u32)>, String> {
    (0..words.half()?)
        .map(|_| Ok((words.half()?, words.half()?)))
        .collect()
}

pub(super) fn read_functions(words: &mut Words<'_>) -> Result<Vec<AotFunction>, String> {
    let count = words.half()?;
    (0..count).map(|_| read_function(words)).collect()
}

/// The call site `put_call` wrote, its record bound to no closure (`unbound_callee`).
pub(super) fn read_call(words: &mut Words<'_>) -> Result<CallSite, String> {
    let (function, pc, callee) = (words.half()?, words.half()?, words.half()?);
    let packed = words.quad()?;
    let proven_args = words.quad()?;
    let [
        callee_register,
        this_register,
        args_register,
        result_register,
    ] = [words.pair()?, words.pair()?, words.pair()?, words.pair()?];
    let argument_places = words.take()?;
    let record = quench_bjit::call_record::CallRecord {
        callee: unbound_callee(),
        packed,
        proven_args,
        callee_register,
        this_register,
        args_register,
        result_register,
        argument_places,
        ..Default::default()
    };
    Ok(CallSite {
        function,
        pc,
        callee,
        record,
    })
}

const FACTS: [ExitFact; 6] = [
    ExitFact::NumberKind,
    ExitFact::Shape,
    ExitFact::Callee,
    ExitFact::Element,
    ExitFact::Global,
    ExitFact::Unclassified,
];

pub(super) fn read_exits(words: &mut Words<'_>) -> Result<ExitTable, String> {
    const KINDS: [ExitKind; 4] = [
        ExitKind::At,
        ExitKind::Inlined,
        ExitKind::Callee,
        ExitKind::Entry,
    ];
    let sigs = (0..words.half()?)
        .map(|_| {
            let kind = *KINDS
                .get(usize::from(words.byte()?))
                .ok_or("an exit kind the image cannot name")?;
            let live = (0..words.half()?)
                .map(|_| Ok((Register::from_raw(words.pair()?), Home::Scratch(words.pair()?))))
                .collect::<Result<Box<[_]>, String>>()?;
            Ok(ExitSig {
                kind,
                live: FrameMap { live },
                facts: read_frame_facts(words)?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let sites = read_sites(words)?;
    Ok(ExitTable { sigs, sites })
}

/// The frame facts `put_frame_facts` writes.
fn read_frame_facts(words: &mut Words<'_>) -> Result<FrameFacts, String> {
    let regs = (0..words.half()?)
        .map(|_| {
            let register = words.pair()?;
            let languages = words.pair()?;
            let shape = match words.byte()? {
                0 => None,
                1 => Some(ExactShape {
                    shape: ShapeId::from_raw(words.half()?),
                    link: read_optional(words)?,
                    layout: read_optional(words)?.map(LayoutId::from_raw),
                }),
                _ => return Err("a frame shape flag the image cannot name".to_string()),
            };
            Ok((register, ArgFact::new(languages, shape)))
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(FrameFacts::of(regs))
}

fn read_optional(words: &mut Words<'_>) -> Result<Option<u32>, String> {
    match words.byte()? {
        0 => Ok(None),
        1 => Ok(Some(words.half()?)),
        _ => Err("an optional word flag the image cannot name".to_string()),
    }
}

fn read_sites(words: &mut Words<'_>) -> Result<Vec<ExitSite>, String> {
    let sites = (0..words.half()?)
        .map(|_| {
            let word = words.quad()?;
            let (sig, id, unit_pc) = (words.half()?, words.half()?, words.half()?);
            let fact = *FACTS
                .get(usize::from(words.byte()?))
                .ok_or("an exit fact the image cannot name")?;
            Ok(ExitSite {
                word,
                sig,
                id,
                unit_pc,
                fact,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(sites)
}

pub(super) fn read_recipes(words: &mut Words<'_>) -> Result<Recipes, String> {
    let shapes = (0..words.half()?)
        .map(|_| read_shape(words))
        .collect::<Result<_, String>>()?;
    let heap_values = (0..words.half()?)
        .map(|_| read_heap_value(words))
        .collect::<Result<_, String>>()?;
    let atoms = (0..words.half()?)
        .map(|_| read_atom(words))
        .collect::<Result<_, String>>()?;
    Ok((shapes, heap_values, atoms))
}

pub(super) fn read_shape(words: &mut Words<'_>) -> Result<ShapeRecipe, String> {
    let prototype = words.half()?;
    let constructor = words.half()?;
    let fields = (0..words.half()?)
        .map(|_| Ok((words.half()?, words.byte()?)))
        .collect::<Result<_, String>>()?;
    Ok(ShapeRecipe {
        prototype: (prototype != NO_PROTOTYPE).then_some(prototype),
        constructor: (constructor != NO_PROTOTYPE).then_some(constructor),
        fields,
    })
}

pub(super) fn read_heap_value(words: &mut Words<'_>) -> Result<HeapValueRecipe, String> {
    let tag = words.byte()?;
    let key = words.half()?;
    Ok(match tag {
        RECIPE_INTRINSIC => HeapValueRecipe::Intrinsic(key),
        RECIPE_GLOBAL => HeapValueRecipe::Global(key),
        RECIPE_STRING => HeapValueRecipe::String(key),
        RECIPE_PROTOTYPE_OF => HeapValueRecipe::PrototypeOf(key),
        RECIPE_CLOSURE_OF => HeapValueRecipe::ClosureOf(key),
        _ => return Err("an AOT image heap value recipe has an unknown kind".into()),
    })
}

pub(super) fn read_atom(words: &mut Words<'_>) -> Result<Box<str>, String> {
    let length = words.half()? as usize;
    let text =
        std::str::from_utf8(words.bytes(length)?).map_err(|_| "an AOT image atom is not text")?;
    Ok(text.into())
}

pub(super) fn read_function(words: &mut Words<'_>) -> Result<AotFunction, String> {
    let id = words.half()?;
    let base = read_base(words)?;
    let lane = match words.byte()? {
        0 => None,
        _ => {
            let fault_poll = words.byte()? != 0;
            let code = read_code(words)?;
            Some(LaneImage {
                code,
                fault_poll,
                exits: read_exits(words)?,
            })
        }
    };
    Ok(AotFunction { id, base, lane })
}

pub(super) fn read_regexps(
    words: &mut Words<'_>,
) -> Result<Vec<quench_runtime::vm::engine_types::AotRegexp>, String> {
    (0..words.half()?)
        .map(|_| {
            let source = read_atom(words)?;
            let (flags, bounds) = (words.byte()?, words.byte()? != 0);
            let length = words.half()? as usize;
            Ok(quench_runtime::vm::engine_types::AotRegexp {
                key: (source, flags, bounds),
                code: words.bytes(length)?.into(),
            })
        })
        .collect()
}

pub(super) fn read_wasm(words: &mut Words<'_>) -> Result<Option<WasmRows>, String> {
    if words.byte()? == 0 {
        return Ok(None);
    }
    let slot = words.half()?;
    let functions = (0..words.half()?)
        .map(|_| match words.byte()? {
            0 => Ok(None),
            _ => read_code(words).map(Some),
        })
        .collect::<Result<_, String>>()?;
    Ok(Some(WasmRows {
        memory_slot: (slot != NO_MEMORY_SLOT).then_some(slot),
        functions,
    }))
}

pub(super) fn read_base(words: &mut Words<'_>) -> Result<BaseImage, String> {
    let code = read_code(words)?;
    let pc_offsets = read_halves(words)?;
    let generic = read_halves(words)?;
    let scratch = words.half()?;
    Ok(BaseImage {
        code,
        pc_offsets,
        generic,
        scratch,
    })
}

pub(super) fn read_halves(words: &mut Words<'_>) -> Result<Box<[u32]>, String> {
    (0..words.half()?).map(|_| words.half()).collect()
}

pub(super) fn read_code(words: &mut Words<'_>) -> Result<RelocatableCode, String> {
    let length = words.half()? as usize;
    let code: Box<[u8]> = words.bytes(length)?.into();
    let relocations = (0..words.half()?)
        .map(|_| read_relocation(words))
        .collect::<Result<_, String>>()?;
    Ok(RelocatableCode { code, relocations })
}

pub(super) fn read_relocation(words: &mut Words<'_>) -> Result<Relocation, String> {
    let offset = words.half()? as usize;
    let kind = reloc_of(words.byte()?)?;
    Ok(Relocation {
        offset,
        kind,
        namespace: words.half()?,
        key: words.half()?,
        addend: words.quad()? as i64,
    })
}
