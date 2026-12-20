//! A prototype as text: its header, its instructions (as op.rs prints them), its constants and,
//! indented, its nested prototypes.

use crate::block::write::write_str;
use crate::block::{Blocks, Ref};
use crate::proto::Proto;
use crate::qc::heap::{Heap, Source};
use crate::value::{TAG_BLOCK, Value};

/// A constant as source text: quoted data and heap values in their source form, the rest as
/// `Value` prints them. `b` holds the quoted data.
pub(crate) fn constant(heap: &mut dyn Heap, b: &Blocks, v: Value) -> String {
    // SAFETY: in-crate callers disassemble prototypes built from this heap.
    unsafe { constant_unchecked(heap, b, v) }
}

/// Formats a raw prototype constant as source text.
///
/// # Safety
/// Any heap pointer in `v` must be live and owned by `heap`; block references must be valid in
/// `b`.
pub unsafe fn constant_unchecked(heap: &mut dyn Heap, b: &Blocks, v: Value) -> String {
    let mut s = String::new();
    // SAFETY: required by this function's contract.
    match unsafe { heap.source(v) } {
        _ if v.is(TAG_BLOCK) => b.write(Ref::node(v.payload() as u32), 0, &mut s),
        Some(Source::Str(text)) => write_str(&text, &mut s),
        Some(Source::Int(i)) => s = i.to_string(),
        None => s = format!("{v:?}"),
    }
    s
}

#[cfg(test)]
pub(crate) fn disasm(heap: &mut dyn Heap, b: &Blocks, p: &Proto) -> String {
    // SAFETY: in-crate callers disassemble prototypes built from this heap.
    unsafe { disasm_unchecked(heap, b, p) }
}

/// Formats a raw prototype and its nested prototypes.
///
/// # Safety
/// Every heap pointer in `p`'s constants must be live and owned by `heap`; block references must
/// be valid in `b`.
pub unsafe fn disasm_unchecked(heap: &mut dyn Heap, b: &Blocks, p: &Proto) -> String {
    let mut out = String::new();
    proto(heap, b, p, "", &mut out);
    out
}

/// Formats one raw prototype without nested prototypes.
///
/// # Safety
/// Every heap pointer in `p`'s constants must be live and owned by `heap`; block references must
/// be valid in `b`.
pub unsafe fn own_unchecked(heap: &mut dyn Heap, b: &Blocks, p: &Proto) -> String {
    let mut out = String::new();
    head(heap, b, p, "", &mut out);
    out
}

fn proto(heap: &mut dyn Heap, b: &Blocks, p: &Proto, indent: &str, out: &mut String) {
    head(heap, b, p, indent, out);
    let inner = format!("{indent}  ");
    for child in &p.protos {
        proto(heap, b, child, &inner, out);
    }
}

fn head(heap: &mut dyn Heap, b: &Blocks, p: &Proto, indent: &str, out: &mut String) {
    let ups: Vec<String> = p.upvals.iter().map(|u| format!("{}{}", if u.in_stack { "r" } else { "u" }, u.index)).collect();
    out.push_str(&format!("{indent}fn {} params={} vararg={} regs={} sites={} upvals=[{}]\n", p.name, p.params, p.vararg, p.regs, p.sites, ups.join(" ")));
    for (pc, ins) in p.code.iter().enumerate() {
        out.push_str(&format!("{indent}  {pc} {ins:?}\n"));
    }
    for (i, &k) in p.consts.iter().enumerate() {
        out.push_str(&format!("{indent}  K{i} = {}\n", constant(heap, b, k)));
    }
}
