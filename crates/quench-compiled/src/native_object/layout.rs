//! The layout of a module's bodies: the coded functions and the IR definitions in one order, the bodies that loop
//! before the bodies that run once (`Temperature::Once`), so the object's code is laid out hot-first. The IR bodies
//! compile on workers (`parallel`) and are defined in that same order.

use super::module::{NativeCode, define_code};
use super::{DefinedSites, NativeFunction, Temperature, check_native_references, define_compiled, parallel};
use cranelift_object::ObjectModule;

/// Defines the bodies of `functions` in layout order (`partition_bodies`). The IR definitions compile on workers
/// (`parallel`) in that order, and each body is defined as its turn comes. Each definition's site table is recorded
/// in that same order.
pub(super) fn define_native_bodies(
    module: &mut ObjectModule,
    isas: parallel::Isas<'_>,
    functions: Vec<NativeFunction>,
    (symbols, representatives): (&[cranelift_module::FuncId], &[usize]),
    data_count: usize,
) -> Result<Vec<DefinedSites>, String> {
    let (slots, definitions) = partition_bodies(functions, (symbols, representatives), data_count)?;
    let mut compiled = parallel::compile_all(isas, definitions)?.into_iter();
    let mut code_sites = Vec::new();
    for slot in slots {
        match slot {
            Slot::Code(index, code) => define_code(module, symbols[index], code)?,
            Slot::Defined => {
                let (at, body) = compiled.next().ok_or("a defined body has no compiled code")?;
                code_sites.push(define_compiled(module, symbols[at], at, body)?);
            }
        }
    }
    Ok(code_sites)
}

/// A body `define_native_bodies` defines, in layout order: a coded function by declaration index, or the next
/// compiled IR definition (`Slot::Defined`, whose compile `partition_bodies` returns in the same order).
enum Slot {
    Code(usize, NativeCode),
    Defined,
}

/// A body before it is laid out: a coded function by declaration index, or a checked IR definition with its symbol.
// Each body is built once and moved into the layout, so boxing the IR of a definition would only add an allocation.
#[allow(clippy::large_enum_variant)]
enum Body {
    Code(usize, NativeCode),
    Defined(parallel::Definition),
}

impl Body {
    fn temperature(&self) -> Temperature {
        match self {
            Self::Code(_, code) => code.temperature,
            Self::Defined((.., temperature)) => *temperature,
        }
    }
}

/// The bodies `define_native_bodies` defines, in layout order: the bodies that loop before the bodies that run once
/// (`Temperature::Once`), coded and IR alike, each group in declaration order. Cranelift appends a defined function
/// to `.text` in the order it is defined, so this order is the image's. The IR definitions that fold into no earlier
/// one are returned apart, in that same order, each with its symbol.
fn partition_bodies(
    functions: Vec<NativeFunction>,
    (symbols, representatives): (&[cranelift_module::FuncId], &[usize]),
    data_count: usize,
) -> Result<(Vec<Slot>, Vec<parallel::Definition>), String> {
    let mut bodies = Vec::new();
    for (index, function) in functions.into_iter().enumerate() {
        match function {
            NativeFunction::Code(code) => bodies.push(Body::Code(index, code)),
            NativeFunction::Definition { .. } if representatives[index] != index => {}
            NativeFunction::Definition { name, function, temperature } => {
                check_native_references(&name, &function, symbols.len(), data_count)?;
                bodies.push(Body::Defined((index, name, symbols[index], function, temperature)));
            }
            NativeFunction::Import { .. } => {}
        }
    }
    bodies.sort_by_key(|body| body.temperature() == Temperature::Once);
    Ok(layout_slots(bodies))
}

/// The layout slots of `bodies` in their order, and the IR definitions among them, in that same order.
fn layout_slots(bodies: Vec<Body>) -> (Vec<Slot>, Vec<parallel::Definition>) {
    let mut slots = Vec::with_capacity(bodies.len());
    let mut definitions = Vec::new();
    for body in bodies {
        match body {
            Body::Code(index, code) => slots.push(Slot::Code(index, code)),
            Body::Defined(definition) => {
                slots.push(Slot::Defined);
                definitions.push(definition);
            }
        }
    }
    (slots, definitions)
}
