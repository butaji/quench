//! A prototype as text: its header, its instructions (as op.rs prints them), its constants and,
//! indented, its nested prototypes.

use crate::proto::Proto;
use crate::qc::heap::Heap;
use crate::qc::reader::write;
use crate::value::Value;

/// A constant as source text: heap values in their source form, the rest as `Value` prints them.
pub fn constant(heap: &mut dyn Heap, v: Value) -> String {
    match heap.tree(v) {
        Some(t) => {
            let mut s = String::new();
            write(&t, &mut s);
            s
        }
        None => format!("{v:?}"),
    }
}

pub fn disasm(heap: &mut dyn Heap, p: &Proto) -> String {
    let mut out = String::new();
    proto(heap, p, "", &mut out);
    out
}

/// One prototype alone, without its nested ones: header, instructions and constants.
pub fn own(heap: &mut dyn Heap, p: &Proto) -> String {
    let mut out = String::new();
    head(heap, p, "", &mut out);
    out
}

fn proto(heap: &mut dyn Heap, p: &Proto, indent: &str, out: &mut String) {
    head(heap, p, indent, out);
    let inner = format!("{indent}  ");
    for child in &p.protos {
        proto(heap, child, &inner, out);
    }
}

fn head(heap: &mut dyn Heap, p: &Proto, indent: &str, out: &mut String) {
    let ups: Vec<String> = p.upvals.iter().map(|u| format!("{}{}", if u.in_stack { "r" } else { "u" }, u.index)).collect();
    out.push_str(&format!("{indent}fn {} params={} vararg={} regs={} sites={} upvals=[{}]\n", p.name, p.params, p.vararg, p.regs, p.sites, ups.join(" ")));
    for (pc, ins) in p.code.iter().enumerate() {
        out.push_str(&format!("{indent}  {pc} {ins:?}\n"));
    }
    for (i, &k) in p.consts.iter().enumerate() {
        out.push_str(&format!("{indent}  K{i} = {}\n", constant(heap, k)));
    }
}
