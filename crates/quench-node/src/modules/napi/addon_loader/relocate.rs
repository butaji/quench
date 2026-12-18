//! Applying the x86_64 RELA relocations of a loaded object. Every symbol binds now, against the
//! global scope, and each undefined weak reference that nothing defines becomes zero.

use super::{
    dynamic::{read_record, Definition, Rela, Table},
    scope, Object,
};
use std::sync::Arc;

const R_X86_64_NONE: u32 = 0;
const R_X86_64_64: u32 = 1;
const R_X86_64_GLOB_DAT: u32 = 6;
const R_X86_64_JUMP_SLOT: u32 = 7;
const R_X86_64_RELATIVE: u32 = 8;
const R_X86_64_DTPMOD64: u32 = 16;
const R_X86_64_DTPOFF64: u32 = 17;
const R_X86_64_TPOFF64: u32 = 18;
const R_X86_64_IRELATIVE: u32 = 37;

/// The undefined-symbol index of relocation `info`: the high 32 bits.
const SYMBOL_SHIFT: u32 = 32;

/// The resolver an IFUNC definition names: a function returning the implementation's address.
type Resolver = unsafe extern "C" fn() -> usize;

/// Applies the object's `DT_RELA` and `DT_JMPREL` relocations, binding against `scope`.
pub(super) fn apply_all(object: &Object, scope: &[Arc<Object>]) -> Result<(), String> {
    apply_table(object, scope, object.dynamic.rela)?;
    apply_table(object, scope, object.dynamic.jmprel)
}

/// Applies every record of one relocation table.
fn apply_table(object: &Object, scope: &[Arc<Object>], table: Table) -> Result<(), String> {
    let size = std::mem::size_of::<Rela>();
    for index in 0..table.size / size {
        // SAFETY: the table lies in the object's mapped image, and `index` is bounded by its size.
        let rela: Rela = unsafe { read_record(table.address + index * size) };
        apply_one(object, scope, &rela)?;
    }
    Ok(())
}

/// Calls the IFUNC resolver at `address` and returns the implementation's address.
fn call_resolver(address: usize) -> usize {
    // SAFETY: `address` is an IFUNC resolver or IRELATIVE target, which takes no arguments and
    // returns the implementation's address.
    let resolver: Resolver = unsafe { std::mem::transmute::<usize, Resolver>(address) };
    // SAFETY: as above.
    unsafe { resolver() }
}

/// The address a definition contributes: its address, or the resolver's result for an IFUNC.
pub(super) fn address_of(definition: Definition) -> usize {
    if definition.ifunc && definition.address != 0 {
        call_resolver(definition.address)
    } else {
        definition.address
    }
}

/// Resolves symbol `index` of `object` against the scope. Index zero is the null symbol.
fn resolve(object: &Object, scope: &[Arc<Object>], index: usize) -> Result<Definition, String> {
    if index == 0 {
        return Ok(Definition::ABSENT);
    }
    let sym = object.sym(index);
    let name = object.name_of(&sym);
    if let Some(found) = scope::global_lookup(name, scope) {
        return Ok(found);
    }
    if sym.is_defined() {
        return Ok(object.definition_at(index));
    }
    if sym.is_weak() {
        return Ok(Definition::ABSENT);
    }
    Err(format!(
        "{}: undefined symbol: {}",
        object.path.to_string_lossy(),
        name.to_string_lossy()
    ))
}

/// The value a symbol-based relocation writes, for `kind` with `addend`.
fn symbol_value(
    object: &Object,
    scope: &[Arc<Object>],
    kind: u32,
    index: usize,
    addend: i64,
) -> Result<u64, String> {
    let definition = resolve(object, scope, index)?;
    let value = match kind {
        R_X86_64_64 => address_of(definition).wrapping_add(addend as usize),
        R_X86_64_DTPMOD64 if index == 0 => object.tls.map_or(0, |image| image.module) as usize,
        R_X86_64_DTPMOD64 => definition.module as usize,
        R_X86_64_DTPOFF64 => definition.value.wrapping_add(addend as u64) as usize,
        _ => address_of(definition),
    };
    Ok(value as u64)
}

/// The value one relocation writes, or `None` for a relocation that writes nothing.
fn relocation_value(
    object: &Object,
    scope: &[Arc<Object>],
    rela: &Rela,
) -> Result<Option<u64>, String> {
    let kind = (rela.info & 0xffff_ffff) as u32;
    let index = (rela.info >> SYMBOL_SHIFT) as usize;
    let bias = object.mapping.bias;
    let addend = rela.addend;
    Ok(Some(match kind {
        R_X86_64_NONE => return Ok(None),
        R_X86_64_RELATIVE => bias.wrapping_add(addend as usize) as u64,
        R_X86_64_IRELATIVE => call_resolver(bias.wrapping_add(addend as usize)) as u64,
        R_X86_64_64 | R_X86_64_GLOB_DAT | R_X86_64_JUMP_SLOT | R_X86_64_DTPMOD64
        | R_X86_64_DTPOFF64 => symbol_value(object, scope, kind, index, addend)?,
        R_X86_64_TPOFF64 => {
            return Err(format!(
                "{}: cannot allocate memory in static TLS block",
                object.path.to_string_lossy()
            ))
        }
        _ => {
            return Err(format!(
                "{}: unsupported relocation type {kind}",
                object.path.to_string_lossy()
            ))
        }
    }))
}

/// Applies one relocation record to the object's image.
fn apply_one(object: &Object, scope: &[Arc<Object>], rela: &Rela) -> Result<(), String> {
    let Some(value) = relocation_value(object, scope, rela)? else {
        return Ok(());
    };
    let place = object.mapping.bias.wrapping_add(rela.offset as usize);
    // SAFETY: the place is a relocation target inside this object's read-write image, which is
    // not yet write-protected (protections apply after relocation).
    unsafe { (place as *mut u64).write_unaligned(value) };
    Ok(())
}
