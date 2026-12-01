//! Emitted object slot tests: object reads.

use super::*;

/// The residual of `staged::own_layout` and `read_slot` reads what the interpreter's
/// reading of the same definition reads, for every form a site may prove, and leaves
/// for the forms it does not handle (values extras displaced, or a form the site did not
/// prove).
#[test]
fn emitted_own_reads_agree_with_the_interpreter_or_leave() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let mut heap = Heap::new();
    let objects = objects_of_every_form(&mut heap);
    for form in [Form::Packed, Form::Arena, Form::Either] {
        for slot in 0..2_u16 {
            let memory = compiled_own_read(&*isa, form, slot);
            // SAFETY: the function reads the record and the arena run it names, both live.
            let run = unsafe {
                std::mem::transmute::<*mut u8, unsafe extern "C" fn(u64, u64) -> u64>(
                    memory.pointer(),
                )
            };
            for (object, values) in &objects {
                let data = heap.object(*object).unwrap();
                let Some(expected) = values.get(usize::from(slot)) else {
                    continue;
                };
                let read = Value::from_bits(unsafe {
                    run(
                        data as *const Object as u64,
                        heap.property_values_base() as u64,
                    )
                });
                let storage = data.plain_property_storage();
                let expected = if handles(form, storage) {
                    *expected
                } else {
                    Value::DELETED
                };
                assert_eq!(read, expected, "{form:?} slot {slot} {storage:?}");
            }
        }
    }
}

/// The residual of `strings::flat_string` and `string_char_code_at` reads what the
/// interpreter's reading of the same rows reads, for each form of string record, and leaves
/// where the rows leave (a slice, a double index, a value that is no string).
#[test]
fn emitted_string_reads_agree_with_the_interpreter_or_leave() {
    use quench_runtime::staged::{Concrete, strings};
    use quench_runtime::vm::wtf16::{JsString, SHORT_ASCII_CAPACITY};
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let memory = compiled_char_code_at(&*isa);
    // SAFETY: the function reads the string record and the units its form names, all live.
    let run = unsafe {
        std::mem::transmute::<*mut u8, unsafe extern "C" fn(u64, u64, u64) -> u64>(memory.pointer())
    };
    let mut heap = Heap::new();
    let long = JsString::from_str(&"q".repeat(SHORT_ASCII_CAPACITY + 4));
    let strings_of_every_form = [
        heap.alloc_string(JsString::from_str("")),
        heap.alloc_string(JsString::from_str("abc")),
        heap.alloc_string(JsString::from_units(&[0x61, 0x20ac])),
        heap.alloc_string(long.substring(1..20)),
        heap.alloc_string(long),
        Value::integer(1),
    ];
    let records = heap.string_record_base().map_or(0, |base| base as u64);
    for string in strings_of_every_form {
        for index in [
            Value::integer(0),
            Value::integer(1),
            Value::integer(2),
            Value::integer(-1),
            Value::number(0.5),
            Value::UNDEFINED,
        ] {
            let mut stage = Concrete::new(std::ptr::null());
            let expected = strings::flat_string(&mut stage, records, string.to_bits(), ())
                .and_then(|flat| {
                    strings::string_char_code_at(&mut stage, flat, index.to_bits(), ())
                })
                .map_or(Value::DELETED, Value::from_bits);
            let read = Value::from_bits(unsafe { run(records, string.to_bits(), index.to_bits()) });
            assert_eq!(
                read,
                expected,
                "{:#x} at {:#x}",
                string.to_bits(),
                index.to_bits()
            );
        }
    }
}

/// A read-only word in a loop is a plain, trusted `load` tagged with its region and
/// movable, the one kind of load the egraph hoists and merges.
#[test]
fn a_readonly_word_read_in_a_loop_is_a_movable_plain_load() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let function = word_summed_in_a_loop(&*isa, Region::LoopEntry.readonly());
    cranelift_codegen::verify_function(&function, &*isa).unwrap();
    let [(opcode, flags)] = accesses(&function)[..] else {
        panic!("one access")
    };
    assert_eq!(opcode, ir::Opcode::Load);
    assert!(flags.readonly() && flags.can_move() && flags.notrap() && flags.aligned());
    assert_eq!(
        flags.alias_region(),
        regions::flags(Region::LoopEntry.readonly()).alias_region()
    );
}

/// A word a store can change keeps its place: not movable, still tagged with its region.
#[test]
fn a_mutable_word_read_in_a_loop_stays_in_the_loop() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let function = word_summed_in_a_loop(&*isa, Region::ObjectSlots.mutable());
    let [(opcode, flags)] = accesses(&function)[..] else {
        panic!("one access")
    };
    assert_eq!(opcode, ir::Opcode::Uload32);
    assert!(!flags.readonly() && !flags.can_move() && flags.notrap());
    assert_eq!(
        flags.alias_region(),
        regions::flags(Region::ObjectSlots.mutable()).alias_region()
    );
}

fn assert_one_cold_block(function: &ir::Function, isa: &dyn cranelift_codegen::isa::TargetIsa) {
    cranelift_codegen::verify_function(&function, &*isa).unwrap();
    assert_eq!(
        function
            .layout
            .blocks()
            .filter(|block| function.layout.is_cold(*block))
            .count(),
        1
    );
}

/// The barrier-log path of a store's gate is a guard failure: the only cold block the
/// gate adds.
#[test]
fn the_barrier_log_path_of_a_store_gate_is_cold() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 3]);
    signature.returns.push(AbiParam::new(types::I64));
    let mut function = ir::Function::with_name_signature(UserFuncName::user(0, 0), signature);
    regions::declare_regions(&mut function);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let [payload, record, value] = builder.block_params(entry).try_into().unwrap();
    let open = Emit {
        builder: &mut builder,
        property_values: None,
        gate: Some(payload),
        payload: None,
    }
    .store_gate(
        quench_runtime::staged::StagedRecordSpace::Object,
        record,
        value,
    );
    let open = builder.ins().uextend(types::I64, open);
    builder.ins().return_(&[open]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    assert_one_cold_block(&function, &*isa);
}

/// The base of a record reservation is read once, before the loop, whether or not the
/// loop calls a helper: a reservation does not move while a run executes, so there is
/// no reload after the call.
#[test]
fn a_record_base_is_read_once_outside_a_loop_with_or_without_a_call() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for with_call in [false, true] {
        assert_eq!(
            record_base_loads_after_optimizing(&*isa, with_call),
            (0, 1),
            "call: {with_call}"
        );
    }
}

/// A formed own read of a record whose layout id names the arena form emits no inline-flag
/// test: the id's one compare proves the form, so the run is the payload's, with no test of the
/// inline bit or of the extras tag. The read is the form the id names, not the one a site saw.
#[test]
fn a_formed_arena_read_emits_no_inline_flag_test() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let mut heap = Heap::new();
    let objects = objects_of_every_form(&mut heap);
    let arena_object = objects
        .iter()
        .map(|(object, _)| *object)
        .find(|object| {
            heap.object(*object).unwrap().plain_property_storage()
                == Some(PlainPropertyStorage::Arena)
        })
        .expect("a wide object keeps its values in the arena");
    let id = heap.object(arena_object).unwrap().hint_shape();
    assert_eq!(ic::form_of_layout(id), Form::Arena);
    let clif = formed_own_read_clif(&*isa, id, 0);
    let inline_form = quench_runtime::tier_surface::NATIVE_OBJECT_LAYOUT.inline_form as u64;
    assert!(
        !clif.contains(&clif_immediate(inline_form)),
        "the arena form tests no inline flag: {clif}"
    );
}
