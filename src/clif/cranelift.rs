//! The printer for processors `x64` does not know: Cranelift.
use crate::clif::{Code, R};
use cranelift_codegen::binemit::Reloc;
use cranelift_codegen::ir::{ExternalName, SourceLoc};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_codegen::{Context, RelocTarget, control::ControlPlane, isa::CallConv, isa::OwnedTargetIsa};

fn isa() -> R<OwnedTargetIsa> {
    let mut flags = settings::builder();
    for (k, v) in [("opt_level", "speed"), ("preserve_frame_pointers", "true"), ("enable_alias_analysis", "true"), ("enable_pinned_reg", "true"), ("enable_verifier", "false")] {
        flags.set(k, v).map_err(|e| format!("cranelift flag {k}: {e}"))?;
    }
    cranelift_native::builder().map_err(|e| e.to_string())?.finish(settings::Flags::new(flags)).map_err(|e| e.to_string())
}

pub fn compile(text: &str, _state: i64) -> R<Code> {
    thread_local! { static ISA: R<OwnedTargetIsa> = isa() }
    let isa = ISA.with(Clone::clone)?;
    let mut func = cranelift_reader::parse_functions(text).map_err(|e| e.to_string())?.pop().ok_or("an empty function")?;
    let own = isa.default_call_conv();
    if func.signature.call_conv == CallConv::SystemV { func.signature.call_conv = own }
    for s in func.dfg.signatures.values_mut() { if s.call_conv == CallConv::SystemV { s.call_conv = own } }
    for f in func.dfg.ext_funcs.values_mut() { f.colocated = true }
    for b in func.layout.blocks().collect::<Vec<_>>() {
        for i in func.layout.block_insts(b).collect::<Vec<_>>() { let at = func.srcloc(i); if !at.is_default() { func.set_srcloc(i, SourceLoc::new(at.bits() + 1)) } }
    }
    let mut ctx = Context::for_function(func);
    ctx.compile(&*isa, &mut ControlPlane::default()).map_err(|e| format!("{:?}", e.inner))?;
    let compiled = ctx.compiled_code().ok_or("a function without compiled code")?;
    let relocs = compiled.buffer.relocs().iter().map(|r| {
        let RelocTarget::ExternalName(ExternalName::User(name)) = &r.target else { return Err(format!("relocation target {:?} is not a unit function", r.target)) };
        let name = ctx.func.params.user_named_funcs().get(*name).ok_or("a reference to an unknown function or symbol")?;
        if !matches!(r.kind, Reloc::Abs8 | Reloc::Arm64Call) { return Err(format!("unsupported relocation {:?}", r.kind)) }
        Ok((r.offset, r.kind == Reloc::Abs8, name.index, r.addend))
    }).collect::<R<_>>()?;
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for s in compiled.buffer.get_srclocs_sorted() { let at = s.loc.as_abs(); if !at.is_default() && runs.last().is_none_or(|r| r.1 != at.bits()) { runs.push((s.start, at.bits())) } }
    Ok(Code { bytes: compiled.code_buffer().to_vec(), relocs, runs })
}
