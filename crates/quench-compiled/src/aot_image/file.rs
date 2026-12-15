//! The file form of an `AotImage`: magic, build id, fingerprint, how closed its program is, the recipe tables and atom
//! texts, the base PC labels, operand records and proven call sites, then per function its base and lane code with
//! relocations. Every number is
//! little-endian; `Words` reads it back and rejects a file that ends early or names an unknown tag.
//!
//! Owner: one pipeline.

use super::{
    AotFunction, AotImage, CallSite, LaneImage,
    base::BaseImage,
    symbols::{HeapValueRecipe, ShapeRecipe},
};
use crate::compiled::ahead_build_id;
use quench_runtime::vm::engine_types::{
    ExitFact, ExitKind, ExitSig, ExitSite, ExitTable, FrameFacts, FrameMap, Home, WasmRows,
};
use quench_runtime::vm::native_code::relocatable_code::{
    PATCHABLE, RelocKind, RelocatableCode, Relocation,
};

const MAGIC: &[u8; 8] = b"QAOT\0\0\0\x0a";
/// The memory slot of Wasm rows whose entry reads no memory.
const NO_MEMORY_SLOT: u32 = u32::MAX;
/// The shape prototype a shape with none names.
const NO_PROTOTYPE: u32 = u32::MAX;
const RECIPE_INTRINSIC: u8 = 0;
const RECIPE_GLOBAL: u8 = 1;
const RECIPE_STRING: u8 = 2;
const RECIPE_PROTOTYPE_OF: u8 = 3;
const RECIPE_CLOSURE_OF: u8 = 4;
/// A relocation kind `RelocatableCode` never holds; the reader rejects it.
const RELOC_UNPATCHABLE: u8 = u8::MAX;

/// Serializes `image` (`from_bytes` reads it back).
pub fn to_bytes(image: &AotImage) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend(image.build_id.to_le_bytes());
    out.extend(image.fingerprint.to_le_bytes());
    out.push(image.world as u8);
    put_recipes(&mut out, image);
    put_sites(&mut out, image);
    put_count(&mut out, image.functions.len());
    for function in &image.functions {
        put_function(&mut out, function);
    }
    put_wasm(&mut out, image.wasm.as_ref());
    put_regexps(&mut out, &image.regexps);
    out
}

/// The image `to_bytes` wrote; an error names what the file lacks or from which build it is.
pub fn from_bytes(bytes: &[u8]) -> Result<AotImage, String> {
    let mut words = Words(
        bytes
            .strip_prefix(MAGIC.as_slice())
            .ok_or("not an AOT image file")?,
    );
    let build_id = words.quad()?;
    if build_id != ahead_build_id() {
        return Err("images from another quench-node build".into());
    }
    let fingerprint = words.quad()?;
    let world = quench_runtime::compile::aot_facts::World::from_byte(words.byte()?)
        .ok_or("an AOT image's world is unknown")?;
    let (shapes, heap_values, atoms) = read_recipes(&mut words)?;
    let labels = read_labels(&mut words)?;
    let calls = (0..words.half()?)
        .map(|_| read_call(&mut words))
        .collect::<Result<_, String>>()?;
    let functions = read_functions(&mut words)?;
    let wasm = read_wasm(&mut words)?;
    let regexps = read_regexps(&mut words)?;
    Ok(AotImage {
        fingerprint,
        build_id,
        world,
        functions,
        shapes,
        heap_values,
        atoms,
        labels,
        calls,
        wasm,
        regexps,
        declined: Vec::new(),
    })
}

#[path = "file/read.rs"]
mod read;
use self::read::*;

fn put_count(out: &mut Vec<u8>, count: usize) {
    out.extend((count as u32).to_le_bytes());
}

fn put_recipes(out: &mut Vec<u8>, image: &AotImage) {
    put_count(out, image.shapes.len());
    for shape in &image.shapes {
        put_shape(out, shape);
    }
    put_count(out, image.heap_values.len());
    for value in &image.heap_values {
        put_heap_value(out, value);
    }
    put_count(out, image.atoms.len());
    for atom in &image.atoms {
        put_count(out, atom.len());
        out.extend(atom.as_bytes());
    }
}

/// The base PC labels, then the call sites.
fn put_sites(out: &mut Vec<u8>, image: &AotImage) {
    put_count(out, image.labels.len());
    for (function, pc) in &image.labels {
        out.extend(function.to_le_bytes());
        out.extend(pc.to_le_bytes());
    }
    put_count(out, image.calls.len());
    for call in &image.calls {
        put_call(out, call);
    }
}

/// A proven call site: its site and callee, and its record's words the plan fixed (the packed header word with
/// its argc, the proven arguments, the registers it names, its argument places); the run-time words are the
/// loader's (`read_call`).
fn put_call(out: &mut Vec<u8>, call: &CallSite) {
    let record = &call.record;
    [call.function, call.pc, call.callee]
        .iter()
        .for_each(|half| out.extend(half.to_le_bytes()));
    out.extend(record.packed.to_le_bytes());
    out.extend(record.proven_args.to_le_bytes());
    [
        record.callee_register,
        record.this_register,
        record.args_register,
        record.result_register,
    ]
    .iter()
    .for_each(|register| out.extend(register.to_le_bytes()));
    out.extend(record.argument_places);
}

fn put_shape(out: &mut Vec<u8>, shape: &ShapeRecipe) {
    out.extend(shape.prototype.unwrap_or(NO_PROTOTYPE).to_le_bytes());
    out.extend(shape.constructor.unwrap_or(NO_PROTOTYPE).to_le_bytes());
    put_count(out, shape.fields.len());
    for (atom, attributes) in shape.fields.iter() {
        out.extend(atom.to_le_bytes());
        out.push(*attributes);
    }
}

fn put_heap_value(out: &mut Vec<u8>, value: &HeapValueRecipe) {
    let (tag, key) = match *value {
        HeapValueRecipe::Intrinsic(key) => (RECIPE_INTRINSIC, key),
        HeapValueRecipe::Global(key) => (RECIPE_GLOBAL, key),
        HeapValueRecipe::String(key) => (RECIPE_STRING, key),
        HeapValueRecipe::PrototypeOf(key) => (RECIPE_PROTOTYPE_OF, key),
        HeapValueRecipe::ClosureOf(key) => (RECIPE_CLOSURE_OF, key),
    };
    out.push(tag);
    out.extend(key.to_le_bytes());
}

fn put_function(out: &mut Vec<u8>, function: &AotFunction) {
    out.extend(function.id.to_le_bytes());
    put_base(out, &function.base);
    match &function.lane {
        Some(lane) => {
            out.push(1);
            out.push(u8::from(lane.fault_poll));
            put_code(out, &lane.code);
            put_exits(out, &lane.exits);
        }
        None => out.push(0),
    }
}

/// A lane body's exit table: its sigs (kind, each stored value's unit register and scratch slot, then the frame
/// facts), then its sites.
fn put_exits(out: &mut Vec<u8>, exits: &ExitTable) {
    put_count(out, exits.sigs.len());
    for sig in &exits.sigs {
        out.push(sig.kind as u8);
        put_count(out, sig.live.live.len());
        for &(slot, home) in sig.live.live.iter() {
            let Home::Scratch(at) = home;
            out.extend(slot.raw().to_le_bytes());
            out.extend(at.to_le_bytes());
        }
        put_frame_facts(out, &sig.facts);
    }
    put_count(out, exits.sites.len());
    for site in &exits.sites {
        out.extend(site.word.to_le_bytes());
        for word in [site.sig, site.id, site.unit_pc] {
            out.extend(word.to_le_bytes());
        }
        out.push(site.fact as u8);
    }
}

fn put_base(out: &mut Vec<u8>, base: &BaseImage) {
    put_code(out, &base.code);
    put_halves(out, &base.pc_offsets);
    put_halves(out, &base.generic);
    out.extend(base.scratch.to_le_bytes());
}

/// Frame facts: each proved register with its language bits and its exact shape, which is a flag byte then the shape,
/// its optional link and its optional layout, each behind a flag byte.
fn put_frame_facts(out: &mut Vec<u8>, facts: &FrameFacts) {
    put_count(out, facts.regs.len());
    for &(register, fact) in facts.regs.iter() {
        out.extend(register.to_le_bytes());
        out.extend(fact.languages.to_le_bytes());
        match fact.shape {
            None => out.push(0),
            Some(shape) => {
                out.push(1);
                out.extend(shape.shape.raw().to_le_bytes());
                put_optional(out, shape.link);
                put_optional(out, shape.layout.map(|layout| layout.raw()));
            }
        }
    }
}

fn put_optional(out: &mut Vec<u8>, word: Option<u32>) {
    match word {
        None => out.push(0),
        Some(word) => {
            out.push(1);
            out.extend(word.to_le_bytes());
        }
    }
}

fn put_halves(out: &mut Vec<u8>, values: &[u32]) {
    put_count(out, values.len());
    for value in values {
        out.extend(value.to_le_bytes());
    }
}

fn put_code(out: &mut Vec<u8>, code: &RelocatableCode) {
    put_count(out, code.code.len());
    out.extend(&*code.code);
    put_count(out, code.relocations.len());
    for relocation in &*code.relocations {
        out.extend((relocation.offset as u32).to_le_bytes());
        out.push(reloc_tag(relocation.kind));
        out.extend(relocation.namespace.to_le_bytes());
        out.extend(relocation.key.to_le_bytes());
        out.extend(relocation.addend.to_le_bytes());
    }
}

/// A relocation kind's tag: its index among the kinds the linker fills (`PATCHABLE`).
fn reloc_tag(kind: RelocKind) -> u8 {
    PATCHABLE
        .iter()
        .position(|patchable| *patchable == kind)
        .map_or(RELOC_UNPATCHABLE, |index| index as u8)
}

fn reloc_of(tag: u8) -> Result<RelocKind, String> {
    PATCHABLE
        .get(usize::from(tag))
        .copied()
        .ok_or_else(|| "an AOT image relocation has an unknown kind".into())
}

type Recipes = (Vec<ShapeRecipe>, Vec<HeapValueRecipe>, Vec<Box<str>>);

/// The Wasm rows, behind a byte that says whether there are any: the memory slot (`NO_MEMORY_SLOT` for none),
/// then per function a byte for whether it has rows, and its rows.
fn put_wasm(out: &mut Vec<u8>, wasm: Option<&WasmRows>) {
    let Some(wasm) = wasm else { return out.push(0) };
    out.push(1);
    out.extend(wasm.memory_slot.unwrap_or(NO_MEMORY_SLOT).to_le_bytes());
    put_count(out, wasm.functions.len());
    for rows in &wasm.functions {
        match rows {
            Some(code) => {
                out.push(1);
                put_code(out, code);
            }
            None => out.push(0),
        }
    }
}

/// The RegExp literals' searches: per search its key's source, flags byte and bounds byte, then its code.
fn put_regexps(out: &mut Vec<u8>, regexps: &[quench_runtime::vm::engine_types::AotRegexp]) {
    put_count(out, regexps.len());
    for regexp in regexps {
        let (source, flags, bounds) = &regexp.key;
        put_count(out, source.len());
        out.extend(source.as_bytes());
        out.extend([*flags, u8::from(*bounds)]);
        put_count(out, regexp.code.len());
        out.extend(&regexp.code);
    }
}

/// A reader of the file's numbers.
pub struct Words<'a>(pub &'a [u8]);

impl<'a> Words<'a> {
    pub fn bytes(&mut self, count: usize) -> Result<&'a [u8], String> {
        let (head, rest) = self
            .0
            .split_at_checked(count)
            .ok_or("an AOT image file ends early")?;
        self.0 = rest;
        Ok(head)
    }
    fn take<const N: usize>(&mut self) -> Result<[u8; N], String> {
        Ok(self.bytes(N)?.try_into().expect("N bytes"))
    }
    pub fn byte(&mut self) -> Result<u8, String> {
        Ok(u8::from_le_bytes(self.take()?))
    }
    pub fn pair(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take()?))
    }
    pub fn half(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    pub fn quad(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take()?))
    }
}
