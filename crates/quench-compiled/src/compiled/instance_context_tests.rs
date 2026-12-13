use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::wasm_compile::displacement_base;
use crate::compiled::wasm_reference_callouts::diagnostic_reference_callout;
use crate::compiled::{
        CallContext, CompiledProgram, DiagnosticReferenceCallout, MemoryArguments,
    };
use crate::compiled_ext_traits::*;
use crate::compiled_prelude::{ProgramId, Vm};
use quench_runtime::Value;
use quench_runtime::tier_surface::{Cell, TableWords};
use quench_runtime::vm::engine_types::ABI_NOT_DIRECT;
use quench_runtime::vm::engine_types::InstanceContext;
use quench_runtime::vm::engine_types::InstanceRecord;
use quench_runtime::vm::engine_types::NativeRoots;
use quench_runtime::vm::tier_queries::WasmBindingArea;

use crate::compiled::instance_context::*;

const WORDS: [usize; 4] = [0x1000, 0x2000, 0x3000, 0x4000];

/// A record whose words all differ from a fresh call context's.
fn record() -> InstanceRecord {
    let mut record = InstanceRecord::new(Value::from_bits(0x11), ProgramId::MAIN, 4);
    record.memory = Value::from_bits(0x22);
    record.memory_length = 7;
    (record.guard_start, record.guard_end) = (WORDS[0], WORDS[1]);
    record.call_reference_diagnostic = WORDS[2];
    record.reference_call_site_count = 3;
    record.import_callout_count = 5;
    record.table = WORDS[3] as *const usize;
    record
}

/// The bytes of `length` at `offset` into `value`.
fn bytes<T>(value: &T, offset: i32, length: usize) -> &[u8] {
    // SAFETY: the offsets are those of fields of `T`, which are initialized.
    unsafe {
        std::slice::from_raw_parts(
            (value as *const T).cast::<u8>().add(offset as usize),
            length,
        )
    }
}

#[test]
fn a_context_takes_the_words_generated_code_copies() {
    let record = record();
    let mut context = CallContext::native_adapter(std::ptr::null_mut(), std::ptr::null(), None);
    context.enter(&record);
    for (at, from, ty) in SWITCHED {
        let length = ty.bytes() as usize;
        assert_eq!(
            bytes(&context, *at, length),
            bytes(&*record, *from, length),
            "{at} {from}"
        );
    }
    assert_eq!(context.instance as usize, record.address());
    assert_eq!(context.table as usize, WORDS[3]);
}

#[test]
fn a_record_names_itself_and_so_does_a_copy_of_it() {
    let record = record();
    let copy = record.clone();
    assert_eq!(
        record.address(),
        &*record as *const InstanceContext as usize
    );
    assert_eq!(copy.address(), &*copy as *const InstanceContext as usize);
    assert_ne!(copy.address(), record.address());
    assert_eq!(copy.globals, copy.global_area.as_ptr());
}

#[test]
fn a_record_is_unpublished_until_an_artifact_is() {
    let record = record();
    assert!(!record.table.is_null() && record.abi == ABI_NOT_DIRECT);
    let arguments = MemoryArguments {
        base: true,
        length: false,
    };
    assert_eq!(arguments.word(), MemoryArguments::BASE);
    assert_ne!(arguments.word(), ABI_NOT_DIRECT);
}

#[test]
fn the_native_roots_hold_what_was_pushed_and_no_more() {
    let mut roots = NativeRoots::new();
    assert!(roots.live().is_empty());
    // SAFETY: the buffer holds `capacity` values, and slot 0 is one of them.
    unsafe { *roots.slots = Value::from_bits(5) };
    roots.set_depth(1);
    assert_eq!(roots.live(), [Value::from_bits(5)]);
    assert_eq!(roots.depth(), 1);
}
