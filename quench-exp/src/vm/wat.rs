//! The op Blocks as one WebAssembly text module (`qc/ops/wat.qc`, the expander, run on the seed
//! compiler): the form every printer of an op consumes. This file supplies what the module is
//! written against: the cell layout (`code.rs`) and the result codes of a coded prim.

use crate::qc::mix::{call, load_source};
use crate::qc::primitives;
use crate::value::{PAYLOAD_BITS, PAYLOAD_MASK, TAG_INT, Value};
use crate::vm::Vm;
use crate::vm::code::{A_BYTE, B_HALF, C_HALF, HEAD, SITE, SITE_WORDS, TARGET};
use crate::vm::run::Status;

/// The expander.
const EXPANDER: &str = include_str!("../../qc/ops/wat.qc");

/// What a coded prim (an `opt`, `try` or `frame` use: a Rust `Option` or `Result`) returns first;
/// its payload words follow.
#[repr(i32)]
pub enum Code {
    None,
    Some,
    Err,
}

const WORD: usize = size_of::<u64>();
const HALF: usize = size_of::<u16>();

/// `(name value)` rows of the layout, and the instruction fields as `(byte-offset bytes)`.
fn layout(vm: &mut Vm) -> Result<Value, Value> {
    let rows: [(&str, i64); 12] = [
        ("word", WORD as i64),
        ("word-shift", WORD.trailing_zeros() as i64),
        ("head", HEAD as i64),
        ("target", TARGET as i64),
        ("site", SITE as i64),
        ("site-words", SITE_WORDS as i64),
        ("payload-mask", PAYLOAD_MASK as i64),
        ("int-bits", (TAG_INT << PAYLOAD_BITS) as i64),
        ("some", Code::Some as i64),
        ("err", Code::Err as i64),
        ("done", Status::Done as i64),
        ("none", Code::None as i64),
    ];
    let fields = [("a", A_BYTE, size_of::<u8>()), ("b", B_HALF * HALF, HALF), ("c", C_HALF * HALF, HALF)];
    let t = vm.table();
    for (name, v) in rows {
        let k = vm.string(name.as_bytes());
        vm.set(t, k, Value::int(v))?;
    }
    for (name, at, bytes) in fields {
        let (k, f) = (vm.string(name.as_bytes()), vm.table());
        vm.set(f, Value::int(1), Value::int(at as i64))?;
        vm.set(f, Value::int(2), Value::int(bytes as i64))?;
        vm.set(t, k, f)?;
    }
    Ok(t)
}

/// The ops module's text.
pub fn ops_wat() -> Result<String, String> {
    module(super::ops::SOURCE)
}

/// The module of the ops `src` defines.
pub fn module(src: &str) -> Result<String, String> {
    let mut vm = Vm::new();
    primitives::register(&mut vm);
    load_source(&mut vm, EXPANDER, "wat")?;
    let src = vm.string(src.as_bytes());
    let forms = call(&mut vm, "qc-read", &[src])?;
    vm.registry.push(forms);
    let layout = layout(&mut vm).map_err(|e| crate::qc::mix::shown(&mut vm, e))?;
    vm.registry.push(layout);
    let text = call(&mut vm, "wat-ops", &[forms, layout])?;
    Ok(String::from_utf8_lossy(&vm.print_value(text)).into_owned())
}

#[cfg(test)]
mod tests {
    use crate::op::NAMES;

    /// Every op has its handler in the module, and the module is balanced text.
    #[test]
    fn every_op_is_a_wat_function() {
        let text = super::ops_wat().expect("the expander runs");
        for name in NAMES {
            assert!(text.contains(&format!("(func $h_{name} ")), "no function for {name}");
        }
        let depth = text.bytes().try_fold(0i64, |d, b| {
            let d = d + i64::from(b == b'(') - i64::from(b == b')');
            (d >= 0).then_some(d)
        });
        assert_eq!(depth, Some(0), "unbalanced module");
    }
}
