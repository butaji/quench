//! The compile of a module's defined functions on one worker per available CPU: a function's compile needs only
//! the function, its symbol and the target, and the module takes the compiled bytes in the order they were given, so
//! the object is the one a sequential compile writes.

use quench_emit::codegen::ir;
use super::Temperature;
use cranelift_module::ModuleReloc;
use quench_emit::jit_backend::code_sites::CodeSites;
use std::sync::Mutex;

/// The ISAs a module's bodies compile for: the module's own, and the one `Temperature::Once` bodies compile for.
pub(super) type Isas<'a> = (
    &'a dyn quench_emit::codegen::isa::TargetIsa,
    &'a dyn quench_emit::codegen::isa::TargetIsa,
);

/// A defined function to compile: its declaration index, name, symbol, IR and temperature.
pub(super) type Definition = (usize, String, cranelift_module::FuncId, ir::Function, Temperature);

/// A defined function's compiled code, as `ObjectModule::define_function_bytes` takes it, with its site table.
pub(super) struct Compiled {
    pub(super) name: String,
    pub(super) alignment: u64,
    pub(super) bytes: Vec<u8>,
    pub(super) relocations: Vec<ModuleReloc>,
    pub(super) sites: CodeSites,
}

/// The ISA a body of `temperature` compiles for: the quick one for `Once`, the module's own for `Hot`.
fn isa_for<'a>((hot, quick): Isas<'a>, temperature: Temperature) -> &'a dyn quench_emit::codegen::isa::TargetIsa {
    match temperature {
        Temperature::Once => quick,
        Temperature::Hot => hot,
    }
}

/// Each of `definitions` compiled, in their order, or the first failure in that order.
pub(super) fn compile_all(
    isas: Isas<'_>,
    definitions: Vec<Definition>,
) -> Result<Vec<(usize, Compiled)>, String> {
    let workers = std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .min(definitions.len());
    let queue = Mutex::new(definitions.into_iter().enumerate());
    let mut done = match workers {
        0 | 1 => drain(isas, &queue),
        _ => std::thread::scope(|scope| {
            let handles: Vec<_> = (0..workers)
                .map(|_| scope.spawn(|| drain(isas, &queue)))
                .collect();
            handles
                .into_iter()
                .flat_map(|handle| {
                    handle
                        .join()
                        .unwrap_or_else(|payload| std::panic::resume_unwind(payload))
                })
                .collect()
        }),
    };
    done.sort_unstable_by_key(|(order, ..)| *order);
    done.into_iter()
        .map(|(_, index, compiled)| compiled.map(|compiled| (index, compiled)))
        .collect()
}

/// One worker of `compile_all`: compiles the definitions it takes from `queue` until it is empty.
fn drain(
    isas: Isas<'_>,
    queue: &Mutex<std::iter::Enumerate<std::vec::IntoIter<Definition>>>,
) -> Vec<(usize, usize, Result<Compiled, String>)> {
    let mut done = Vec::new();
    while let Some((order, (index, name, id, function, temperature))) =
        queue.lock().ok().and_then(|mut queue| queue.next())
    {
        let isa = isa_for(isas, temperature);
        done.push((order, index, compile(isa, id, name, function)));
    }
    done
}

/// One defined function's code, relocations and site table.
fn compile(
    isa: &dyn quench_emit::codegen::isa::TargetIsa,
    id: cranelift_module::FuncId,
    name: String,
    function: ir::Function,
) -> Result<Compiled, String> {
    quench_emit::jit_backend::compile_function(function, isa, None, |code, function| {
        let relocations = code
            .buffer
            .relocs()
            .iter()
            .map(|relocation| ModuleReloc::from_mach_reloc(relocation, function, id))
            .collect();
        Ok(CodeSites::of(code).map(|sites| Compiled {
            name: name.clone(),
            alignment: u64::from(code.buffer.min_alignment),
            bytes: code.code_buffer().to_vec(),
            relocations,
            sites,
        }))
    })
    .map_err(|error| format!("{name}: {}", error.reason()))?
    .ok_or_else(|| format!("{name}: a catching call site whose handler or frame is unknown"))
}
