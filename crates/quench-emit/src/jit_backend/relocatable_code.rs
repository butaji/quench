//! Relocatable machine code from the code generator's output: each relocation of a compiled function
//! named by its symbol (`quench_runtime::vm::native_code::relocatable_code` holds the linking).

use cranelift_codegen::{CompiledCode, MachReloc, RelocTarget, binemit::Reloc, ir};
use quench_runtime::vm::native_code::relocatable_code::{RelocKind, RelocatableCode, Relocation};

/// The code `compiled` holds, each relocation resolved to its symbol; `None` where one
/// names anything but a user symbol or cannot be patched.
pub fn extract(compiled: &CompiledCode, function: &ir::Function) -> Option<RelocatableCode> {
    extract_or_reason(compiled, function).ok()
}

/// `extract`, naming the first relocation it cannot carry: its target is no user symbol, the
/// function's table does not hold its name, or its kind is one an image cannot patch.
pub fn extract_or_reason(
    compiled: &CompiledCode,
    function: &ir::Function,
) -> Result<RelocatableCode, String> {
    let relocations = compiled
        .buffer
        .relocs()
        .iter()
        .map(|relocation| image_relocation(relocation, function))
        .collect::<Result<Box<[Relocation]>, String>>()?;
    Ok(RelocatableCode {
        code: compiled.code_buffer().into(),
        relocations,
    })
}

/// The relocation kind of the code generator's `kind`, where an image can patch it.
fn patchable_kind(kind: Reloc) -> Option<RelocKind> {
    let kind = match kind {
        Reloc::Abs8 => RelocKind::Abs8,
        Reloc::X86PCRel4 => RelocKind::X86PCRel4,
        Reloc::X86CallPCRel4 => RelocKind::X86CallPCRel4,
        Reloc::X86CallPLTRel4 => RelocKind::X86CallPLTRel4,
        Reloc::Arm64Call => RelocKind::Arm64Call,
        Reloc::Aarch64AdrPrelPgHi21 => RelocKind::Aarch64AdrPrelPgHi21,
        Reloc::Aarch64AddAbsLo12Nc => RelocKind::Aarch64AddAbsLo12Nc,
        Reloc::Abs4 => RelocKind::Abs4,
        _ => return None,
    };
    Some(kind)
}

/// The code generator's relocation kind of an image's `kind`.
pub fn code_generator_kind(kind: RelocKind) -> Reloc {
    match kind {
        RelocKind::Abs8 => Reloc::Abs8,
        RelocKind::X86PCRel4 => Reloc::X86PCRel4,
        RelocKind::X86CallPCRel4 => Reloc::X86CallPCRel4,
        RelocKind::X86CallPLTRel4 => Reloc::X86CallPLTRel4,
        RelocKind::Arm64Call => Reloc::Arm64Call,
        RelocKind::Aarch64AdrPrelPgHi21 => Reloc::Aarch64AdrPrelPgHi21,
        RelocKind::Aarch64AddAbsLo12Nc => Reloc::Aarch64AddAbsLo12Nc,
        RelocKind::Abs4 => Reloc::Abs4,
    }
}

/// The relocation `relocation` of `function`'s compiled code, as an image carries it.
fn image_relocation(relocation: &MachReloc, function: &ir::Function) -> Result<Relocation, String> {
    let RelocTarget::ExternalName(ir::ExternalName::User(name)) = &relocation.target else {
        return Err(format!(
            "relocation {:#x} targets no user symbol ({:?})",
            relocation.offset, relocation.target
        ));
    };
    let name = function
        .params
        .user_named_funcs()
        .get(*name)
        .ok_or_else(|| {
            format!(
                "relocation {:#x} names a symbol the function does not hold",
                relocation.offset
            )
        })?;
    let kind = patchable_kind(relocation.kind).ok_or_else(|| {
        format!(
            "relocation {:#x} names {:?}, which an image cannot patch",
            relocation.offset, relocation.kind
        )
    })?;
    Ok(Relocation {
        offset: usize::try_from(relocation.offset)
            .map_err(|_| format!("relocation {:#x} is out of range", relocation.offset))?,
        kind,
        namespace: name.namespace,
        key: name.index,
        addend: relocation.addend,
    })
}
