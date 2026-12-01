//! Compiled-tier regressions: slots.

use super::*;
#[path = "slots/holder_reads.rs"]
mod holder_reads;
#[path = "slots/widening.rs"]
mod widening;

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

fn typed_source(source: &str, typescript: bool) -> String {
    if typescript {
        source.replace("(n,x)", "(n:number,x:number):number")
    } else {
        source.to_owned()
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
            let source = typed_source(source, typescript);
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

fn four_word_signature(isa: &dyn cranelift_codegen::isa::TargetIsa) -> Signature {
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 4]);
    signature.returns.push(AbiParam::new(types::I64));
    signature
}

fn field_binding(
    builder: &mut FunctionBuilder,
    cache: quench_runtime::vm::FieldCache,
    parameters: &[ir::Value],
) -> FieldSlotBinding {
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
    let slot = binding.slot.read(builder);
    binding.arena = binding.arena.bind(builder, slot);
    binding
}

fn holder_read_function(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    cache: quench_runtime::vm::FieldCache,
    site: u16,
) -> ir::Function {
    let signature = four_word_signature(isa);
    let mut native = ir::Function::with_name_signature(UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut native, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let parameters = builder.block_params(entry).to_vec();
    let binding = field_binding(&mut builder, cache, &parameters);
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
