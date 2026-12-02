//! Diagnostics of the compiled tiers: perf maps, peak memory, JIT dumps, and the profile-native-ops fallback kinds.

use super::*;

/// With `QUENCH_TRACE=perf-map`, names each function's code (`kind-index`) in `/tmp/perf-PID.map`
/// and writes the code to `/tmp/quench-jit-PID-BASE.bin` for disassembly at `BASE` (diagnostics).
pub(super) fn write_perf_map(
    kind: &str,
    base: usize,
    bytes: &[u8],
    spans: &[(usize, usize, usize)],
) {
    if !quench_runtime::trace::Channel::PerfMap.on() {
        return;
    }
    use std::io::Write;
    let pid = std::process::id();
    if let Ok(mut map) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(format!("/tmp/perf-{pid}.map"))
    {
        for &(offset, len, index) in spans {
            let _ = writeln!(map, "{:x} {len:x} {kind}-{index}", base + offset);
        }
    }
    let _ = std::fs::write(format!("/tmp/quench-jit-{pid}-{base:x}.bin"), bytes);
}
/// Compile one admitted OSR region and publish it through the shared executable-memory path.
/// The process's peak resident set in KiB, for `QUENCH_TRACE=jit-peak`.
pub(super) fn process_peak_rss_kib() -> i64 {
    // SAFETY: `getrusage` writes into the struct this call owns.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: as above; RUSAGE_SELF names this process.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) } != 0 {
        return 0;
    }
    // Darwin counts bytes, Linux KiB.
    #[cfg(target_vendor = "apple")]
    {
        usage.ru_maxrss / BYTES_PER_KIBIBYTE
    }
    #[cfg(not(target_vendor = "apple"))]
    {
        usage.ru_maxrss
    }
}
/// The directory the `jit-dump` trace channel names: each loop region and body
/// compiled writes its machine code and its CLIF there (`dump_native_code`), for attaching
/// instruction-level profiles to native code.
pub(super) fn native_dump_directory() -> Option<&'static std::path::Path> {
    quench_runtime::trace::Channel::JitDump
        .value()
        .map(std::path::Path::new)
}

/// What a dumped piece of native code was compiled for: a loop region, named by its header's
/// bytecode position, or a function's body, named by its function and, where it has one, the
/// byte offset of its scalar entry (the per-call path the C-parity gate measures).
#[derive(Clone, Copy)]
pub(crate) enum DumpSite {
    Loop {
        header: u32,
    },
    Body {
        function: u32,
        scalar: Option<usize>,
    },
}

impl std::fmt::Display for DumpSite {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Loop { header } => write!(out, "loop header={header}"),
            Self::Body {
                function,
                scalar: None,
            } => write!(out, "body function={function}"),
            Self::Body {
                function,
                scalar: Some(at),
            } => write!(out, "body function={function} scalar={at}"),
        }
    }
}

/// Writes compiled code's executable mapping as `code-<n>.bin` and its CLIF as `code-<n>.clif`
/// into `directory`, numbered in compilation order, and reports what it was compiled for and
/// where the mapping lives on stderr. A failed write leaves the run as it is.
pub(super) fn dump_native_code(
    directory: &std::path::Path,
    site: DumpSite,
    code: &CodeMemory,
    clif: &str,
) {
    // SAFETY: the mapping is `code.length` readable bytes while `code` lives.
    let bytes = unsafe { std::slice::from_raw_parts(code.pointer(), code.length()) };
    dump_native_bytes(directory, site, bytes, Some(code.pointer()), clif);
}

/// Publication is diagnostic data, not a reason to allocate executable memory.
pub(super) fn dump_native_bytes(
    directory: &std::path::Path,
    site: DumpSite,
    bytes: &[u8],
    address: Option<*mut u8>,
    clif: &str,
) {
    static COMPILED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let number = COMPILED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let _ = std::fs::write(directory.join(format!("code-{number:03}.bin")), bytes);
    let _ = std::fs::write(directory.join(format!("code-{number:03}.clif")), clif);
    match address {
        Some(address) => eprintln!(
            "QUENCH_JS_JIT_DUMP code-{number:03} {site} address={address:p} bytes={}",
            bytes.len()
        ),
        None => eprintln!(
            "QUENCH_JS_JIT_DUMP code-{number:03} {site} unpublished bytes={}",
            bytes.len()
        ),
    }
}
#[cfg(feature = "profile-native-ops")]
// HAND-WRITTEN [Operation LoadCapture]
// Why: matches the LoadCapture row and the GetField test by hand to name the native fallback kind.
// Delete by: a fallback kind query on the staged row (staged/meaning.rs) replaces this opcode-by-opcode naming.
pub(super) fn native_operation_fallback_kind(
    vm: &Vm,
    frame: usize,
    instruction: WideInstruction,
) -> &'static str {
    if meaning_compiled::is_jump_binary_false(instruction) {
        return branch_fallback_kind(vm, frame, instruction);
    }
    // merge: `is_capture_read` does not exist on the staged Operation; match the decoded LoadCapture instead.
    if matches!(
        quench_runtime::staged::Operation::<u64, ()>::of(instruction),
        Some(quench_runtime::staged::Operation::LoadCapture { .. })
    ) {
        return capture_fallback_kind(vm, frame, instruction);
    }
    if !meaning_compiled::is_get_field(instruction) {
        return "other";
    }
    if vm.frames[frame].function == 0 {
        return "root";
    }
    if field_result_unsupported(instruction) {
        return "result-flags";
    }
    let Some(FieldLookup::Atom {
        base, cache_site, ..
    }) = instruction.field_lookup()
    else {
        return "nested";
    };
    let receiver = match field_receiver(vm, frame, base) {
        Ok(receiver) => receiver,
        Err(kind) => return kind,
    };
    field_storage_fallback_kind(vm, frame, receiver, cache_site)
}

#[cfg(feature = "profile-native-ops")]
pub(super) fn branch_fallback_kind(
    vm: &Vm,
    frame: usize,
    instruction: WideInstruction,
) -> &'static str {
    let Some((strict, _)) =
        quench_runtime::vm::operations::equality_operator(instruction.binary_operator_field())
    else {
        return "branch-relation";
    };
    let registers = &vm.frames[frame].registers;
    let constants = vm.programs.constants(vm.frames[frame].program);
    let (Some(left), Some(right)) = (
        branch_operand(registers, constants, instruction.operand_b()),
        branch_operand(registers, constants, instruction.operand_c()),
    ) else {
        return "branch-computed-operand";
    };
    branch_equality_kind(strict, left, right)
}

#[cfg(feature = "profile-native-ops")]
pub(super) fn branch_operand(
    registers: &[Value],
    constants: &[Value],
    operand: Operand,
) -> Option<Value> {
    match operand.kind() {
        Some(OperandKind::Register) => registers.get(usize::from(operand.payload())).copied(),
        Some(OperandKind::Constant) => constants.get(usize::from(operand.payload())).copied(),
        _ => None,
    }
}

#[cfg(feature = "profile-native-ops")]
pub(super) fn branch_equality_kind(strict: bool, left: Value, right: Value) -> &'static str {
    if branch_has_nullish(left, right) {
        return if strict {
            "branch-strict-nullish"
        } else {
            "branch-loose-nullish"
        };
    }
    if left.as_bool().is_some() || right.as_bool().is_some() {
        return if strict {
            "branch-strict-boolean"
        } else {
            "branch-loose-boolean"
        };
    }
    if left.direct_object_index().is_some() || right.direct_object_index().is_some() {
        return "branch-direct-object";
    }
    "branch-other-equality"
}

#[cfg(feature = "profile-native-ops")]
pub(super) fn branch_has_nullish(left: Value, right: Value) -> bool {
    left.is_null() || left.is_undefined() || right.is_null() || right.is_undefined()
}

#[cfg(feature = "profile-native-ops")]
pub(super) fn capture_fallback_kind(
    vm: &Vm,
    frame: usize,
    instruction: WideInstruction,
) -> &'static str {
    if instruction.capture_depth() != 0 {
        return "capture-outer-depth";
    }
    let Some((slots, root)) = vm.current_capture_slots(frame) else {
        return "capture-cache-miss";
    };
    // SAFETY: current_capture_slots checked the frame and collection epoch.
    let slots = unsafe { &*slots };
    match slots.state(usize::from(instruction.capture_slot())) {
        Some(quench_runtime::heap::EnvironmentSlotState::Owned(value)) if !value.is_deleted() => {
            if vm
                .owned_capture(slots, root, instruction.capture_slot())
                .is_none()
            {
                "capture-root-projection"
            } else if root.is_some() {
                "capture-root-owned"
            } else {
                "capture-function-owned"
            }
        }
        Some(quench_runtime::heap::EnvironmentSlotState::Owned(_)) => "capture-tdz",
        Some(quench_runtime::heap::EnvironmentSlotState::Shared(_)) => "capture-shared",
        None => "capture-slot-miss",
    }
}

#[cfg(feature = "profile-native-ops")]
pub(super) fn field_result_unsupported(instruction: WideInstruction) -> bool {
    instruction.writes_current_this()
        || instruction.numeric_local_target().is_some()
        || !(instruction.result_flags() == 0
            || (instruction.returns_from_frame() && instruction.result_flags() == RETURN_REGISTER))
}

#[cfg(feature = "profile-native-ops")]
pub(super) fn field_receiver(
    vm: &Vm,
    frame: usize,
    base: FieldBase,
) -> Result<Value, &'static str> {
    if base == FieldBase::THIS {
        if !vm.frames[frame].fixed_this {
            return Err("uninitialized-this");
        }
        return Ok(vm.frames[frame].this);
    }
    let Some(register) = base.register_index() else {
        return Err("unsupported-base");
    };
    let Some(value) = vm.frames[frame].registers.get(usize::from(register)) else {
        return Err("invalid-register");
    };
    Ok(*value)
}

#[cfg(feature = "profile-native-ops")]
pub(super) fn field_storage_fallback_kind(
    vm: &Vm,
    frame: usize,
    receiver: Value,
    cache_site: u16,
) -> &'static str {
    if receiver.direct_object_index().is_none() {
        return "non-direct-object";
    }
    let Some(object) = vm.heap_reads().object(receiver) else {
        return "missing-object";
    };
    if object.inline_properties().is_some() {
        "inline-storage"
    } else if object.plain_storage_start().is_none() {
        "extras-storage"
    } else if vm.active_program != vm.frames[frame].program {
        "inactive-program"
    } else {
        cached_field_fallback_kind(vm, object, vm.field_cache_entry(cache_site))
    }
}

#[cfg(feature = "profile-native-ops")]
pub(super) fn cached_field_fallback_kind(
    vm: &Vm,
    object: &quench_runtime::heap::cell::Object,
    cache: quench_runtime::vm::FieldCache,
) -> &'static str {
    if cache.holder != NO_FIELD_HOLDER {
        prototype_field_fallback_kind(vm, object, cache)
    } else if cache.receiver != object.exact_shape() {
        "own-shape-miss"
    } else {
        "own-shape-match"
    }
}

#[cfg(feature = "profile-native-ops")]
pub(super) fn prototype_field_fallback_kind(
    vm: &Vm,
    object: &quench_runtime::heap::cell::Object,
    cache: quench_runtime::vm::FieldCache,
) -> &'static str {
    if cache.receiver != object.exact_shape() {
        "prototype-receiver-shape-miss"
    } else if let Some(record) = object.proto_link().object_record_id() {
        prototype_holder_fallback_kind(vm.heap_reads().object_record_by_id(record), cache.holder)
    } else {
        "prototype-non-record"
    }
}

#[cfg(feature = "profile-native-ops")]
pub(super) fn prototype_holder_fallback_kind(
    holder: &quench_runtime::heap::cell::Object,
    expected_shape: u32,
) -> &'static str {
    if holder.exact_shape() != expected_shape {
        "prototype-holder-shape-miss"
    } else if holder.inline_properties().is_some() {
        "prototype-holder-inline"
    } else if holder.extras_storage_start().is_some() {
        "prototype-holder-extras"
    } else if holder.plain_storage_start().is_some() {
        "prototype-holder-plain"
    } else {
        "prototype-holder-other-storage"
    }
}
