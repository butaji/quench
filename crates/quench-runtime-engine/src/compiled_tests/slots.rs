//! Compiled-tier regressions: slots.

use super::*;

#[test]
fn slot_widening_unlinks_compiled_readers_without_releasing_active_code() {
    let program = quench_runtime::Engine::specialize(
        "var receiver={edgeValue:1}; function read(){var n=0;for(var i=0;i<5;i++)n=(n+receiver.edgeValue)|0;return n;} read();",
        "slot-reader-retirement.js").unwrap();
    let mut vm = quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
    quench_runtime::test_support::execute(&mut vm, &program).unwrap();
    vm.programs.enable_js_lane_methods();
    let function = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == "read")
        })
        .unwrap();
    let method = vm
        .compile_lane_method(
            &program,
            function as u32,
            &|_, _| Vec::new(),
            &|_| (0, 0),
            Vec::new(),
            &[],
        )
        .unwrap();
    assert!(
        !method.dependencies.slots.is_empty(),
        "the actual field read must subscribe"
    );
    let published = {
        let (mut facts, programs) = vm.fact_watch();
        programs.publish_lane_method(method, &mut facts)
    }
    .unwrap();
    let active = published.lease().unwrap();
    let weak = Rc::downgrade(&active);
    let receiver_atom = vm.intern_atom("receiver");
    let receiver = vm.own_property(vm.realm.globals, receiver_atom).unwrap();
    let atom = vm.intern_atom("edgeValue");
    let shape = vm.heap_reads().object(receiver).unwrap().shape();
    let slot = vm.shape_slot(shape, atom).unwrap();
    vm.store_property_slot(receiver, slot, Value::integer(2));
    assert!(published.lease().is_some());
    vm.store_property_slot(receiver, slot, Value::number(0.5));
    assert!(
        published.lease().is_none(),
        "widening retires future entry at the write"
    );
    assert_eq!(
        vm.heap_reads()
            .property_get(vm.heap_reads().object(receiver).unwrap(), slot),
        Some(Value::number(0.5))
    );
    assert!(
        weak.upgrade().is_some(),
        "retirement preserves the active code lease"
    );
    drop(active);
    assert!(weak.upgrade().is_none());
}

fn assert_integer_results(
    compiled: &CompiledJsFunction,
    interrupt: &quench_runtime::ExecutionInterrupt,
    format: NativeNumberResult,
    source: &str,
) {
    for n in [-1, 0, 3] {
        for x in [i32::MIN, -1, 0, i32::MAX] {
            let expected = if format == NativeNumberResult::Int32 && n >= 0 {
                x.wrapping_add(n)
            } else {
                x
            };
            let result = direct_call(compiled, &[Value::integer(n), Value::integer(x)], interrupt);
            assert!(
                matches!(result, Some(value) if value.to_bits() == Value::integer(expected).to_bits()),
                "{source}:n={n},x={x}"
            );
        }
    }
}

fn assert_float_results_preserved(
    compiled: &CompiledJsFunction,
    interrupt: &quench_runtime::ExecutionInterrupt,
) {
    for x in [
        -0.0,
        1.5,
        f64::MIN_POSITIVE,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        let result = direct_call(compiled, &[Value::integer(1), Value::number(x)], interrupt);
        assert!(
            matches!(result, Some(value) if value.to_bits() == Value::number(x).to_bits()),
            "mixed result preserves {x:?}"
        );
    }
}

fn assert_annotations_are_not_proofs(
    compiled: &CompiledJsFunction,
    interrupt: &quench_runtime::ExecutionInterrupt,
) {
    for value in [Value::UNDEFINED, Value::TRUE, Value::NULL] {
        assert!(
            direct_call(compiled, &[value, Value::integer(1)], interrupt).is_none(),
            "TS annotations are not input proofs"
        );
    }
}

#[test]
fn numeric_result_signature_joins_typed_returns_and_preserves_float_values() {
    let integer = "function choose(n,x){n=n|0;x=x|0;if(n<0)return x|0;for(let i=0;i<n;i=(i+1)|0)x=(x+1)|0;return x|0;}";
    let mixed = "function choose(n,x){n=n|0;if(n<0)return x|0;return x*1;}";
    for typescript in [false, true] {
        for (source, format) in [
            (integer, NativeNumberResult::Int32),
            (mixed, NativeNumberResult::Float64),
        ] {
            let source = if typescript {
                source.replace("(n,x)", "(n:number,x:number):number")
            } else {
                source.to_owned()
            };
            let program = if typescript {
                quench_runtime::Engine::specialize_typescript(&source, "result-signature.ts")
            } else {
                quench_runtime::Engine::specialize(&source, "result-signature.js")
            }
            .unwrap();
            let artifact =
                compile_js_typed_numeric_region(&program, 1).expect("shared typed return region");
            assert_eq!(artifact.result, format);
            let compiled = CompiledJsFunction::from_artifact(artifact).unwrap();
            let interrupt = quench_runtime::ExecutionInterrupt::default();
            assert_integer_results(&compiled, &interrupt, format, &source);
            if format == NativeNumberResult::Float64 {
                assert_float_results_preserved(&compiled, &interrupt);
            }
            assert_annotations_are_not_proofs(&compiled, &interrupt);
            interrupt.request_termination();
            assert!(
                direct_call(
                    &compiled,
                    &[Value::integer(1), Value::integer(1)],
                    &interrupt
                )
                .is_none()
            );
        }
    }
}

#[derive(Clone, Copy)]
enum Edge {
    Store,
    Domain,
    Pointer,
}

fn function_named(program: &ResidualProgram, name: &str) -> usize {
    program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap()
}

/// The widening program of `native_widening_edges_retire_readers_before_guest_store`, run once.
fn widening_program_and_vm() -> (ResidualProgram, Vm) {
    let program = quench_runtime::Engine::specialize(
            "var receiver={edgeValue:1,a:2,b:3}; function read(){var n=0;for(var i=0;i<5;i++)n=(n+receiver.edgeValue)|0;return n;} function write(x){receiver.edgeValue=x;} function make(n){return function store(){this.edgeValue=n;};} var setter=make(0.5);setter.call(receiver);write(1);read();",
            "native-widening-edge.js").unwrap();
    let mut vm = quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
    quench_runtime::test_support::execute(&mut vm, &program).unwrap();
    vm.programs.enable_js_lane_methods();
    (program, vm)
}

#[test]
fn native_widening_edges_retire_readers_before_guest_store() {
    for edge in [Edge::Store, Edge::Domain, Edge::Pointer] {
        let (program, mut vm) = widening_program_and_vm();
        let reader = function_named(&program, "read");
        let writer = function_named(&program, "write");
        // merge: HEAD found the register-receiver store (`base: Some`, not strict).
        let store = program
            .function(writer)
            .instructions()
            .find(|i| {
                matches!(
                    quench_runtime::staged::Operation::<u64, ()>::of(*i),
                    Some(quench_runtime::staged::Operation::SetField {
                        base: Some(_),
                        strict: false,
                        ..
                    })
                )
            })
            .unwrap();
        let method = vm
            .compile_lane_method(
                &program,
                reader as u32,
                &|_, _| Vec::new(),
                &|_| (0, 0),
                Vec::new(),
                &[],
            )
            .unwrap();
        assert!(!method.dependencies.slots.is_empty());
        let published = {
            let (mut facts, programs) = vm.fact_watch();
            programs.publish_lane_method(method, &mut facts)
        }
        .unwrap();
        let active = published.lease().unwrap();
        let atom = vm.intern_atom("receiver");
        let receiver = vm.own_property(vm.realm.globals, atom).unwrap();
        let shape = vm.heap_reads().object(receiver).unwrap().shape();
        let slot = vm.shape_slot(shape, store.atom_index()).unwrap();
        let residual = (&program as *const ResidualProgram).addr() as u64;
        let machine = (&mut vm as *mut Vm).addr() as u64;
        // Each edge uses the same live VM/program and exact slot as a native
        // region; rejection must precede the guest store or raw pointer escape.
        let admitted = unsafe {
            match edge {
                Edge::Domain => field_write_admission_in_lane(
                    machine,
                    residual,
                    shape as u64,
                    slot as u64,
                    quench_runtime::typed_ir::SlotType::from_type(
                        quench_runtime::typed_ir::Type::NUMBER,
                    ) as u64,
                ),
                Edge::Store => field_set_in_lane(
                    machine,
                    residual,
                    receiver,
                    store.atom_index() as u64,
                    store.cache_site_index() as u64,
                    Value::number(0.5),
                ),
                Edge::Pointer => u64::from(
                    vm.cached_field_store_pointer(
                        &program,
                        receiver,
                        store.atom_index(),
                        store.cache_site_index(),
                        quench_runtime::typed_ir::Type::NUMBER,
                    )
                    .is_some(),
                ),
            }
        };
        assert_eq!(admitted, 0, "widening must exit before mutation");
        assert!(published.lease().is_none());
        assert_slot_widens_on_next_entry(&mut vm, receiver, shape, slot);
        drop(active);
    }
}

/// Checks that a refused widening left the slot's integer domain in place, and that the wider domain
/// is admitted by the next entry's write.
fn assert_slot_widens_on_next_entry(vm: &mut Vm, receiver: Value, shape: u32, slot: usize) {
    assert_eq!(
        vm.heap.slot_type(shape, slot),
        quench_runtime::typed_ir::Type::NUMBER
    );
    assert_eq!(
        vm.heap_reads()
            .property_get(vm.heap_reads().object(receiver).unwrap(), slot),
        Some(Value::integer(1))
    );
    vm.store_property_slot(receiver, slot, Value::number(0.5));
    assert!(
        vm.admit_slot_writes_as(shape, slot, quench_runtime::typed_ir::Type::NUMBER, false),
        "the wider domain is admitted on the next entry"
    );
    assert_eq!(vm.heap.unrepresented_slots(), 0);
}

#[test]
fn jit_loop_slots_preserve_widening_and_reentry() {
    let source = concat!(
        "run({count:4096,value:0},1);\n",
        include_str!("../../quench-runtime/tests/fixtures/loop-slot-lifetime.js"),
        "\nthrow 42;"
    );
    for typescript in [false, true] {
        let program = if typescript {
            quench_runtime::Engine::specialize_typescript(source, "jit-loop-slots.cts")
        } else {
            quench_runtime::Engine::specialize(source, "jit-loop-slots.cjs")
        }
        .unwrap();
        let mut vm =
            quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
        vm.set_execution_mode(ExecutionMode::Compiled);
        let error = quench_runtime::test_support::execute(&mut vm, &program).unwrap_err();
        assert_eq!(error.thrown_value(), Some(Value::integer(42)), "{error}");
    }
}

fn bound_field_function(isa: &dyn cranelift_codegen::isa::TargetIsa, bound: bool) -> ir::Function {
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 4]);
    signature.returns.push(AbiParam::new(types::I64));
    let mut native = ir::Function::with_name_signature(UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut native, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let p = builder.block_params(entry).to_vec();
    let arena = FieldArena::Unbound {
        values: p[0],
        length: p[1],
    };
    let arena = if bound {
        arena.bind(&mut builder, p[3])
    } else {
        arena
    };
    let miss = builder.create_block();
    let address = arena.address(&mut builder, p[2], FieldSlot::Bound(p[3]), miss);
    builder.ins().return_(&[address]);
    builder.switch_to_block(miss);
    let deleted = builder
        .ins()
        .iconst(types::I64, Value::DELETED.to_bits() as i64);
    builder.ins().return_(&[deleted]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    native
}

#[test]
fn bound_field_arena_preserves_slot_bounds() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for bound in [false, true] {
        let native = bound_field_function(&*isa, bound);
        let memory = compile_native_function(native, &*isa, usize::MAX, CodeMemory::new).unwrap();
        // SAFETY: this function performs integer address arithmetic only and
        // never dereferences the synthetic arena or returned address.
        let run = unsafe {
            std::mem::transmute::<*mut u8, unsafe extern "C" fn(u64, u64, u64, u64) -> u64>(
                memory.pointer(),
            )
        };
        let width = quench_runtime::tier_surface::NATIVE_OBJECT_LAYOUT.property_value_size as u64;
        let base = width;
        for (length, storage, slot) in [
            (0, 0, 0),
            (1, 0, 0),
            (1, 0, 1),
            (1, 0, 2),
            (3, 1, 1),
            (3, 2, 1),
            (u64::from(u32::MAX), u64::from(u32::MAX), 0),
            (
                u64::from(u32::MAX) + u64::from(u16::MAX) + 1,
                u64::from(u32::MAX),
                u64::from(u16::MAX),
            ),
        ] {
            let expected = if storage + slot < length {
                base + (storage + slot) * width
            } else {
                Value::DELETED.to_bits()
            };
            assert_eq!(
                unsafe { run(base, length, storage, slot) },
                expected,
                "bound={bound}, length={length}, storage={storage}, slot={slot}"
            );
        }
    }
}

#[test]
fn nullable_slot_observations_keep_checks_across_execution_tiers() {
    quench_runtime::test_support::on_compile_stack(|| {
        let source = include_str!("../../quench-runtime/tests/fixtures/nullable-slot-writes.js");
        let program =
            quench_runtime::Engine::specialize(source, "nullable-slot-writes.js").unwrap();
        let native = quench_runtime::NativeJsProgram::compile_eager(program.clone()).unwrap();
        for mode in [
            ExecutionMode::Interpreted,
            ExecutionMode::Compiled,
            ExecutionMode::NativeOnly,
        ] {
            let mut vm =
                quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
            vm.programs.enable_js_lane_methods();
            vm.set_execution_mode(mode);
            if mode == ExecutionMode::NativeOnly {
                vm.execute_native_program(&native, true).unwrap();
            } else {
                quench_runtime::test_support::execute(&mut vm, &program).unwrap();
            }
            let atom = vm.lookup_atom("answer").unwrap();
            // Local Node oracle: 3000 warm writes, 12 widening cases, 64 later writes.
            assert_eq!(
                vm.own_property(vm.realm.globals, atom),
                Some(Value::integer(3076))
            );
        }
    });
}

fn holder_read_function(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    cache: quench_runtime::vm::FieldCache,
    site: u16,
) -> ir::Function {
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 4]);
    signature.returns.push(AbiParam::new(types::I64));
    let mut native = ir::Function::with_name_signature(UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut native, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let parameters = builder.block_params(entry).to_vec();
    let mut binding = FieldSlotBinding {
        receiver: builder.ins().iconst(types::I32, i64::from(cache.receiver)),
        holder: builder.ins().iconst(types::I32, i64::from(cache.holder)),
        slot: FieldSlot::Bound(builder.ins().iconst(types::I64, i64::from(cache.slot))),
        records: parameters[0],
        arena: FieldArena::Unbound {
            values: parameters[1],
            length: parameters[2],
        },
        writes: None,
        admitted: None,
    };
    let slot = binding.slot.read(&mut builder);
    binding.arena = binding.arena.bind(&mut builder, slot);
    let miss = builder.create_block();
    let unused = builder.ins().iconst(types::I64, 0);
    let (address, _) = emit_js_cached_field_slot(
        &mut builder,
        unused,
        parameters[3],
        site,
        true,
        miss,
        Some(binding),
        None,
        None,
    );
    let value = builder
        .ins()
        .load(types::I64, MemFlagsData::trusted(), address, 0);
    builder.ins().return_(&[value]);
    builder.switch_to_block(miss);
    let deleted = builder
        .ins()
        .iconst(types::I64, Value::DELETED.to_bits() as i64);
    builder.ins().return_(&[deleted]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    native
}

#[test]
fn native_holder_read_does_not_require_receiver_arena_storage() {
    for (source, inline_holder) in [
        (
            "function read(o){return o.method;} function Box(){} Box.prototype.method=42; Box.prototype.pad=0; globalThis.box=new Box(); box.own=1; read(box);",
            false,
        ),
        (
            "function read(o){return o.method;} function Box(){} Box.prototype.method=42; globalThis.box=new Box(); box.own=1; read(box);",
            true,
        ),
    ] {
        let program = quench_runtime::Engine::specialize(source, "packed-holder.js").unwrap();
        let mut vm =
            quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
        quench_runtime::test_support::execute(&mut vm, &program).unwrap();
        let atom = vm.lookup_atom("box").unwrap();
        let receiver = vm.own_property(vm.realm.globals, atom).unwrap();
        assert!(
            vm.heap_reads()
                .object(receiver)
                .unwrap()
                .inline_properties()
                .is_some()
        );
        let (cache, site) = assert_holder_field_cache(&vm, receiver, inline_holder);
        assert_native_holder_read(&vm, receiver, cache, site);
    }
}

/// Checks that the `read` function's field site caches the prototype's `method` for the receiver, and
/// that the holder's storage has the layout under test. Returns the cache and its site.
fn assert_holder_field_cache(
    vm: &Vm,
    receiver: Value,
    inline_holder: bool,
) -> (quench_runtime::vm::FieldCache, u16) {
    let program = vm.programs.get(ProgramId::MAIN).unwrap();
    let function = program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "read")
        })
        .unwrap();
    let site = program
        .function(function)
        .instructions()
        .find_map(|instruction| match instruction.field_lookup() {
            Some(FieldLookup::Atom { cache_site, .. }) => Some(cache_site),
            _ => None,
        })
        .unwrap();
    let cache = vm.field_cache_entry(site);
    assert_ne!(cache.holder, quench_runtime::vm::NO_FIELD_HOLDER);
    assert_eq!(
        vm.record_field_entry_hit(cache, receiver),
        Some(Value::number(42.0))
    );
    let prototype = vm.heap_reads().object(receiver).unwrap().proto();
    let holder = vm.heap_reads().object(prototype).unwrap();
    assert_eq!(holder.exact_shape(), cache.holder);
    assert_eq!(holder.inline_properties().is_some(), inline_holder);
    assert_eq!(holder.extras_storage_start().is_some(), !inline_holder);
    (cache, site)
}

/// Runs the compiled holder read on the receiver and on two non-receivers, which must read deleted.
fn assert_native_holder_read(
    vm: &Vm,
    receiver: Value,
    cache: quench_runtime::vm::FieldCache,
    site: u16,
) {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let native = holder_read_function(&*isa, cache, site);
    let memory = compile_native_function(native, &*isa, usize::MAX, CodeMemory::new).unwrap();
    // SAFETY: the four inputs name this VM's live reservation, arena and
    // receiver. No guest call or collection occurs while the code runs.
    let run = unsafe {
        std::mem::transmute::<*mut u8, unsafe extern "C" fn(usize, *const Value, usize, u64) -> u64>(
            memory.pointer(),
        )
    };
    let (values, length) = vm.heap_reads().native_property_values();
    let records = vm.heap_reads().object_record_base().unwrap() as usize;
    assert_eq!(
        Value::from_bits(unsafe { run(records, values, length, receiver.to_bits()) }),
        Value::number(42.0)
    );
    // A receiver that has not proved the cached shape cannot read this slot.
    assert_eq!(
        unsafe { run(records, values, length, Value::NULL.to_bits()) },
        Value::DELETED.to_bits()
    );
    assert_eq!(
        unsafe { run(records, values, length, vm.realm.globals.to_bits()) },
        Value::DELETED.to_bits()
    );
}

#[test]
fn activation_admits_only_authoritative_this_and_dense_function_captures() {
    let mut vm = semantic_vm("throw 7;");
    let receiver = vm.object();
    vm.frames[0].this = receiver;
    vm.frames[0].fixed_this = false;
    JsStepDispatch::with(
        &mut vm,
        ProgramId::MAIN,
        0,
        0,
        false,
        true,
        |activation, _| {
            assert!(activation.fixed_this_slot.is_null());
        },
    )
    .unwrap();
    vm.frames[0].fixed_this = true;
    let slots = quench_runtime::tier_surface::EnvironmentSlots::from(vec![Value::number(7.0)]);
    vm.frames[0].capture_cache = quench_runtime::vm::CaptureCache {
        env: vm.frames[0].env,
        captured: vm.frames[0].captured,
        epoch: vm.cache_epochs.gc,
        slots: &slots,
        root: None,
    };
    JsStepDispatch::with(
        &mut vm,
        ProgramId::MAIN,
        0,
        0,
        false,
        true,
        |activation, vm| {
            assert_eq!(
                activation.fixed_this_slot,
                &vm.frames[0].this as *const Value
            );
            assert!(quench_bjit::shared_words::capture_values(activation.captures_word()) != 0);
        },
    )
    .unwrap();
    vm.frames[0].capture_cache.root = Some(Some(ProgramId::MAIN.raw()));
    JsStepDispatch::with(
        &mut vm,
        ProgramId::MAIN,
        0,
        0,
        false,
        true,
        |activation, _| {
            assert_eq!(
                quench_bjit::shared_words::capture_values(activation.captures_word()),
                0
            );
        },
    )
    .unwrap();
}

#[test]
fn typed_native_loops_preserve_stores_in_native_only_and_unspecialized_execution() {
    let source = "function tail(node) { while(node.next!==null) { node.mark=node.mark+1; node=node.next; } return node; } const end={next:null,mark:0}; const head={next:end,mark:0}; for(let i=0;i<40;i++) { if(tail(head)!==end) throw 'identity'; } throw head.mark;";
    for specialized in [false, true] {
        let mut program =
            quench_runtime::Engine::specialize(source, "native-loop-store.js").unwrap();
        program.specialized = specialized;
        let native = quench_runtime::NativeJsProgram::compile_eager(program).unwrap();
        let mut vm =
            quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
        vm.set_execution_mode(ExecutionMode::NativeOnly);
        let error = vm.execute_native_program(&native, true).unwrap_err();
        assert_eq!(error.thrown_value(), Some(Value::number(40.0)));
    }
}
