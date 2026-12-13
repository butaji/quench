//! Shared Cranelift target and executable-code backend for JavaScript and Wasm.
//!
//! Frontends retain their own bytecode semantics, but all tiers request a
//! target ISA from this cache and publish code through the same W^X memory
//! implementation in `compiled.rs`.

use cranelift_codegen::settings::{self, Configurable, OptLevel};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::{Mutex, OnceLock};

pub mod code_sites;
mod isa;
pub mod relocatable_code;
#[quench_macros::test_visible]
#[cfg(feature = "jit")]
mod select;
pub mod site_layout;
mod worker;
pub use isa::{IsaBaseline, NativeTarget};
pub mod builder;
#[allow(unused_imports)]
pub use worker::{OffThread, run_in_background};

type TargetIsa = dyn cranelift_codegen::isa::TargetIsa;

/// Whether Cranelift verifies the IR of every compile, and regalloc2 checks every allocation
/// it makes: in debug builds, where tests check each lowering, and in the tier-stress build,
/// which compiles everything it can (the ISA is shared by every VM of the process); not in release, where the verifier cost about a quarter
/// of every JIT compile's instructions (npm semver/browserslist `--jit`, 2026-10-24).
fn verify_ir() -> bool {
    cfg!(debug_assertions) || cfg!(feature = "tier-stress")
}

/// Publication determines relocation policy and code-generation effort, not language
/// semantics or lowering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CodePublication {
    #[cfg(feature = "jit")]
    ExecutableMemory,
    RelocatableObject,
    /// Copy-and-patch stencils: executable memory whose continuations are
    /// tail calls, which Cranelift emits only with frame pointers.
    #[cfg(feature = "jit")]
    Stencil,
}

impl CodePublication {
    /// The Cranelift settings a publication fixes.
    fn settings(self) -> &'static [(&'static str, &'static str)] {
        match self {
            #[cfg(feature = "jit")]
            Self::ExecutableMemory => &[("is_pic", "false")],
            Self::RelocatableObject => &[("is_pic", "true")],
            #[cfg(feature = "jit")]
            Self::Stencil => &[("is_pic", "false"), ("preserve_frame_pointers", "true")],
        }
    }
}

/// The effective Cranelift pipeline shared by all language frontends.
/// Quick skips mid-end optimization. Only Large also changes register allocation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CompileLevel {
    Quick,
    /// A body too large for the optimizer's and the backtracking allocator's scratch memory: no
    /// mid-end, one-pass register allocation.
    Large,
    SpeedAndSize,
    #[default]
    Optimized,
}

impl CompileLevel {
    pub const fn opt_level(self) -> OptLevel {
        match self {
            Self::Quick | Self::Large => OptLevel::None,
            Self::SpeedAndSize => OptLevel::SpeedAndSize,
            Self::Optimized => OptLevel::Speed,
        }
    }
}

impl From<OptLevel> for CompileLevel {
    fn from(level: OptLevel) -> Self {
        match level {
            OptLevel::None => Self::Quick,
            OptLevel::Speed => Self::Optimized,
            OptLevel::SpeedAndSize => Self::SpeedAndSize,
        }
    }
}

/// Declares the symbol `(namespace, key)` in `function`, a relocation the loader patches: the
/// one form every position-independent constant takes (stencil holes, `lane_region::relocs`).
pub fn declare_symbol(
    function: &mut cranelift_codegen::ir::Function,
    namespace: u32,
    key: u32,
) -> cranelift_codegen::ir::GlobalValue {
    use cranelift_codegen::ir;
    let name = function.declare_imported_user_function(ir::UserExternalName::new(namespace, key));
    function.create_global_value(ir::GlobalValueData::Symbol {
        name: ir::ExternalName::user(name),
        offset: ir::immediates::Imm64::new(0),
        colocated: false,
        tls: false,
    })
}

/// The function's reference to `signature`: the one it imported already, or a new import.
/// Cranelift keeps one `SigRef` per imported signature and lowers each one's ABI, so the call
/// sites of one shape share a reference instead of importing the signature again each.
pub fn signature_ref(
    function: &mut cranelift_codegen::ir::Function,
    signature: cranelift_codegen::ir::Signature,
) -> cranelift_codegen::ir::SigRef {
    match function
        .dfg
        .signatures
        .iter()
        .find(|(_, imported)| **imported == signature)
    {
        Some((reference, _)) => reference,
        None => function.import_signature(signature),
    }
}

/// The executable-memory ISA of every JavaScript JIT tier.
pub fn target_isa() -> Option<Arc<TargetIsa>> {
    target_isa_level(CompileLevel::default())
}

/// Parse a Cranelift option only at the text boundary.
pub fn target_isa_at(opt_level: &'static str) -> Option<Arc<TargetIsa>> {
    target_isa_level(opt_level.parse::<OptLevel>().ok()?.into())
}

pub fn target_isa_for(
    opt_level: &'static str,
    publication: CodePublication,
) -> Option<Arc<TargetIsa>> {
    target_isa_with(publication, opt_level.parse::<OptLevel>().ok()?.into())
}

/// The executable-memory ISA of JS and Wasm code compiled at `level`.
#[cfg(feature = "jit")]
pub fn target_isa_level(level: CompileLevel) -> Option<Arc<TargetIsa>> {
    target_isa_with(CodePublication::ExecutableMemory, level)
}

/// Without the JIT no code is published to executable memory.
#[cfg(not(feature = "jit"))]
pub fn target_isa_level(_level: CompileLevel) -> Option<Arc<TargetIsa>> {
    None
}

fn target_isa_with(publication: CodePublication, level: CompileLevel) -> Option<Arc<TargetIsa>> {
    type IsaCache = HashMap<(CodePublication, CompileLevel), Arc<TargetIsa>>;
    static CACHE: OnceLock<Mutex<IsaCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (publication, level);
    let mut entries = cache.lock().ok()?;
    if let Some(isa) = entries.get(&key) {
        return Some(Arc::clone(isa));
    }

    let target = match publication {
        CodePublication::RelocatableObject => NativeTarget::default(),
        #[cfg(feature = "jit")]
        _ => NativeTarget::host(),
    };
    let isa = build_isa(publication, level, &target).ok()?;
    entries.insert(key, Arc::clone(&isa));
    Some(isa)
}

/// The relocatable ISA of AOT code on `target`: its CPU baseline and triple, never the host's CPU.
pub fn relocatable_isa(target: &NativeTarget) -> Result<Arc<TargetIsa>, String> {
    build_isa(CodePublication::RelocatableObject, CompileLevel::Optimized, target)
}

fn build_isa(
    publication: CodePublication,
    level: CompileLevel,
    target: &NativeTarget,
) -> Result<Arc<TargetIsa>, String> {
    let mut flags = settings::builder();
    flags
        .set("opt_level", &level.opt_level().to_string())
        .map_err(|error| error.to_string())?;
    if level == CompileLevel::Large {
        flags.set("regalloc_algorithm", "single_pass").map_err(|error| error.to_string())?;
    }
    for (name, value) in publication.settings() {
        flags.set(name, value).map_err(|error| error.to_string())?;
    }
    let verify = verify_ir();
    for check in ["enable_verifier", "regalloc_checker"] {
        let value = if verify { "true" } else { "false" };
        flags.set(check, value).map_err(|error| error.to_string())?;
    }
    target.isa(settings::Flags::new(flags))
}

/// Compilation failures shared by the native publishers. Relocation admission
/// and publication failures belong to the consumer, not Cranelift lowering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeCompileRejection {
    Cranelift,
    Relocations,
    EmptyCode,
    CodeSizeBudget,
    Publish,
}

impl NativeCompileRejection {

    pub const fn reason(self) -> &'static str {
        match self {
            Self::Cranelift => "cranelift-compile-error",
            Self::Relocations => "unresolved-relocations",
            Self::EmptyCode => "empty-code",
            Self::CodeSizeBudget => "code-size-budget",
            Self::Publish => "code-publication-failed",
        }
    }
}

/// Lower once, retaining relocations and their symbolic name table until the
/// consumer has linked or published the artifact. This avoids an extra code copy.
/// A missing size limit preserves the Wasm compiler's existing admission policy.
/// The consumer reads the function's parameters only (its relocation names): its instructions
/// are dropped once lowered (`Context::release_ir`).
pub fn compile_function<T>(
    function: cranelift_codegen::ir::Function,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    max_code_bytes: Option<usize>,
    consume: impl FnOnce(
        &cranelift_codegen::CompiledCode,
        &cranelift_codegen::ir::Function,
    ) -> Result<T, NativeCompileRejection>,
) -> Result<T, NativeCompileRejection> {
    compile_function_reading(function, isa, max_code_bytes, true, consume)
}

/// `compile_function` for a consumer that reads the compiled function's instructions too
/// (`release_ir` false).
pub fn compile_function_reading<T>(
    mut function: cranelift_codegen::ir::Function,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    max_code_bytes: Option<usize>,
    release_ir: bool,
    consume: impl FnOnce(
        &cranelift_codegen::CompiledCode,
        &cranelift_codegen::ir::Function,
    ) -> Result<T, NativeCompileRejection>,
) -> Result<T, NativeCompileRejection> {
    // A build without the JIT (a static image's support) links no code generator: its native code is
    // the image's, lowered by `quench compile`.
    if !cfg!(feature = "jit") {
        return Err(NativeCompileRejection::Cranelift);
    }
    crate::vm::engine_calls::declare_regions(&mut function);
    #[cfg(feature = "jit")]
    select::convert(&mut function);
    let mut context = COMPILE_CONTEXT
        .with(|held| held.take())
        .unwrap_or_else(cranelift_codegen::Context::new);
    context.clear();
    context.func = function;
    context.release_ir = release_ir;
    #[cfg(feature = "jit")]
    {
        context.after_branches = Some(select::after_branches);
    }
    let outcome = compile_held_context(&mut context, isa, max_code_bytes, consume);
    // One context per compiling thread keeps its scratch for the next compile, as Cranelift
    // means a `Context` to be reused: `clear` keeps every table's capacity, so the next
    // compile of a body of the same size allocates nothing anew (lane bodies are 8k to 17k
    // instructions, and dropping their scratch after each compile reallocated all of it).
    context.clear();
    COMPILE_CONTEXT.with(|held| held.set(Some(context)));
    outcome
}

/// Compiles the function `context` holds and hands its code to `consume`, unless Cranelift rejects it or
/// its code exceeds `max_code_bytes`.
fn compile_held_context<T>(
    context: &mut cranelift_codegen::Context,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    max_code_bytes: Option<usize>,
    consume: impl FnOnce(
        &cranelift_codegen::CompiledCode,
        &cranelift_codegen::ir::Function,
    ) -> Result<T, NativeCompileRejection>,
) -> Result<T, NativeCompileRejection> {
    let compiled = context
        .compile(
            isa,
            &mut cranelift_codegen::control::ControlPlane::default(),
        )
        .map(|compiled| compiled.code_buffer().len());
    match compiled {
        Err(_) => Err(NativeCompileRejection::Cranelift),
        Ok(0) => Err(NativeCompileRejection::EmptyCode),
        Ok(size) if max_code_bytes.is_some_and(|limit| size > limit) => {
            Err(NativeCompileRejection::CodeSizeBudget)
        }
        Ok(_) => consume(
            context.compiled_code().expect("successful compilation"),
            &context.func,
        ),
    }
}

thread_local! {
    static COMPILE_CONTEXT: std::cell::Cell<Option<cranelift_codegen::Context>> = const { std::cell::Cell::new(None) };
}

/// Drops the compiling thread's held context (`compile_function`): its tables are a cache sized
/// by the largest body compiled, megabytes the thread would otherwise keep through every idle
/// period. The thread calls this when its queue drains, so the next burst allocates them anew.
pub fn release_compile_context() {
    drop(COMPILE_CONTEXT.with(std::cell::Cell::take));
}

#[cfg(all(test, feature = "jit", target_arch = "x86_64"))]
mod vendor_patch_tests;

#[cfg(all(test, feature = "jit"))]
mod branch_shape_tests;

#[cfg(all(test, feature = "jit"))]
#[path = "jit_backend/tests.rs"]
mod tests;

#[cfg(all(test, not(feature = "jit")))]
mod execution_only_tests {
    #[test]
    fn executable_code_publication_is_unavailable_without_jit() {
        for level in ["none", "speed", "speed_and_size"] {
            assert!(super::target_isa_at(level).is_none());
        }
    }
}
