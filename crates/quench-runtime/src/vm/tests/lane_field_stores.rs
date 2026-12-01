//! VM regressions: lane field stores.

use super::*;

#[test]
fn lane_polymorphic_field_stores_keep_assignment_semantics() {
    // A store site past one shape writes each recorded shape's slot in the lane; a receiver
    // that gains the property, a frozen one and an accessor still take the general store.
    let source = r#"
      const out = [];
      class P { constructor(k) { this["w" + k] = k; this.pos = 0; } step(v) { this.pos = v; } }
      const ps = []; for (let k = 0; k < 6; k++) ps.push(new P(k));
      for (let r = 0; r < 100; r++) for (const p of ps) p.step(r + p.pos);
      out.push(ps.map((p) => p.pos).join(","));
      function set(o, v) { o.x = v; }
      const os = [{ x: 0, a: 1 }, { x: 0, b: 1 }, { x: 0, c: 1 }];
      for (let r = 0; r < 50; r++) for (const o of os) set(o, r);
      const fresh = {}; set(fresh, "added"); out.push(fresh.x, os.map((o) => o.x).join(","));
      const frozen = Object.freeze({ x: 1, a: 1 }); set(frozen, 9); out.push(frozen.x);
      const acc = { a: 1, set x(v) { out.push("setter " + v); } }; set(acc, 5);
      print(out.join(" "));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "lane-polymorphic-stores.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["4950,4950,4950,4950,4950,4950 added 49,49,49 1 setter 5"]
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_own_field_stores_fall_back_exactly() {
    assert_lane_matches_interpreter(
        LANE_OWN_FIELD_STORES_FALL_BACK_EXACTLY_SOURCE,
        "js-jit-general-own-field-store.js",
        &[],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_fused_field_copy_preserves_effects_and_collection() {
    assert_lane_matches_interpreter(
        r#"
      function copy() { this.out = this.holder.value; return this.out; }
      function install(owner, n) { owner.holder.value = { n }; owner.copy(); }
      const holder = { a: 1, b: 2, value: 7 };
      const target = { a: 1, b: 2, c: 3, holder, out: 0, copy };
      for (let i = 0; i < 64; i++) if (target.copy() !== 7) throw Error('field copy');
      $262.gc();
      install(target, 8);
      install(target, 9);
      $262.gc();
      if (target.out.n !== 9) throw Error('field copy barrier');
      let reads = 0;
      Object.defineProperty(holder, 'value', { get() { reads++; return 10; }, configurable: true });
      if (target.copy() !== 10 || reads !== 1) throw Error('getter fallback');
      Object.defineProperty(holder, 'value', { value: 11, writable: true, configurable: true });
      let writes = 0;
      Object.defineProperty(target, 'out', { set(value) { writes += value; }, configurable: true });
      target.copy();
      if (writes !== 11) throw Error('setter fallback');
    "#,
        "js-jit-field-copy.js",
        &[],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_initialized_this_loads_preserve_lexical_fallback() {
    assert_lane_matches_interpreter(
        r#"
      function receiver() { 'use strict'; const value = this; if (value === null) return 1; return value; }
      const object = { receiver };
      for (let i = 0; i < 64; i++) if (object.receiver() !== object) throw Error('this identity');
      if (receiver.call(null) !== 1 || receiver.call(undefined) !== undefined) throw Error('strict this');
      class Base {}
      class Derived extends Base {
        constructor() {
          const read = () => this;
          let caught = false;
          try { read(); } catch (error) { caught = error instanceof ReferenceError; }
          if (!caught) throw Error('uninitialized lexical this');
          super();
          if (read() !== this) throw Error('initialized lexical this');
        }
      }
      new Derived();
    "#,
        "js-jit-load-this.js",
        &[],
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_initialized_this_writes_fall_back_exactly() {
    assert_lane_matches_interpreter(
        r#"
      function write(value) { this.x = value; }
      function writeStrict(value) { 'use strict'; this.x = value; }
      function setYoung(owner, n) { owner.write({ n }); }
      const target = { a: 1, b: 2, c: 3, x: 0, write, writeStrict };
      for (let i = 0; i < 64; i++) { target.write(i); target.writeStrict(i + 1); }
      if (target.x !== 64) throw Error('cached writes');
      $262.gc();
      setYoung(target, 7);
      setYoung(target, 8);
      $262.gc();
      if (target.x.n !== 8) throw Error('heap write barrier');
      let seen = 0;
      Object.defineProperty(target, 'x', { set(value) { seen = value; }, configurable: true });
      target.write(71);
      if (seen !== 71) throw Error('accessor');
      Object.defineProperty(target, 'x', { value: 1, writable: false, configurable: true });
      target.write(2);
      if (target.x !== 1) throw Error('sloppy readonly');
      let threw = false;
      try { target.writeStrict(2); } catch (error) { threw = error instanceof TypeError; }
      if (!threw || target.x !== 1) throw Error('strict readonly');
      let proxyCalls = 0;
      const proxy = new Proxy(target, { set() { proxyCalls++; return true; } });
      write.call(proxy, 5);
      if (proxyCalls !== 1) throw Error('proxy');
    "#,
        "js-jit-this-store.js",
        &[],
    );
}

#[test]
fn lane_feedback_stores_take_polymorphic_own_slots() {
    // A store to `this` across receivers of two shapes, which a body left at, stores through
    // the site's megamorphic own entries (`Vm::polymorphic_own_field_store_hit`), a widening
    // double among them, and every read sees what the interpreter's does.
    let source = r#"
     (function () {
      function inherits(child, parent) { function I() {} I.prototype = parent.prototype; child.prototype = new I(); }
      function B(a) { this.a = a; this.direction = 0; }
      B.prototype.choose = function (k) { this.direction = (k & 1) ? 1 : -1; if (k % 7 === 0) this.direction = 0.5; return this.direction; };
      function S(a) { this.a = a; this.direction = 0; this.scale = 2; this.offset = 3; } inherits(S, B);
      const xs = [new B(1), new S(2), new B(3), new S(4)];
      let t = 0;
      for (let r = 0; r < 30000; r++) for (let i = 0; i < xs.length; i++) t += xs[i].choose(r + i) + xs[i].direction;
      globalThis.answer = t;
     })();
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(17138.0));
}

#[test]
#[cfg(not(quench_profiled))]
fn lane_bodies_leave_before_a_store_changes_property_storage() {
    use crate::bytecode::Op;
    let program = Engine::specialize(
        r#"
      function put(value) {
        this.value = value;
        return this.value + 1;
      }
      function aliasPut(value) {
        const alias = this;
        this.value = value;
        return alias.value + 1;
      }
      globalThis.direct = { value: 0 };
      globalThis.aliased = { value: 0 };
      for (let i = 0; i < 100; i++) {
        put.call(direct, 0);
        aliasPut.call(aliased, 0);
      }
    "#,
        "lane-storage-transition.js",
    )
    .unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    for (name, object_name) in [("put", "direct"), ("aliasPut", "aliased")] {
        let id = program
            .functions
            .iter()
            .position(|body| {
                body.header()
                    .name
                    .is_some_and(|atom| &program.atoms[atom as usize] == name)
            })
            .unwrap();
        let body = program.function(id);
        let instructions: Vec<_> = body.instructions().collect();
        let store_pc = instructions
            .iter()
            .position(|instruction| {
                matches!(instruction.op(), Op::SetThisField | Op::SetThisFieldStrict)
            })
            .unwrap();
        let method = vm
            .compile_lane_method(
                &program,
                id as u32,
                &|_, _| Vec::new(),
                &|_| (0, 0),
                Vec::new(),
                &[],
            )
            .expect("warmed lane method");
        let atom = vm.intern_atom(object_name);
        let receiver = vm.own_property(vm.realm.globals, atom).unwrap();
        let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
        registers[0] = Value::number(0.5);
        let pc = vm
            .run_lane_method(
                &method,
                false,
                super::super::program_store::ProgramId::MAIN,
                &program,
                registers.as_mut_ptr(),
                receiver,
                std::ptr::null(),
                std::ptr::null_mut(),
            )
            .caller_pc()
            .expect("caller exit");
        assert_eq!(
            pc, store_pc,
            "{name}: decline before changing the native entry's storage facts"
        );
        let value_atom = vm.intern_atom("value");
        assert_eq!(
            vm.own_property(receiver, value_atom),
            Some(Value::integer(0))
        );
        let atom = vm.intern_atom(name);
        let function = vm.own_property(vm.realm.globals, atom).unwrap();
        assert_eq!(
            vm.call_value(&program, function, receiver, &[Value::number(0.5)])
                .unwrap(),
            Value::number(1.5)
        );

        // The same artifact proves the new arena form at its next entry.
        registers.fill(Value::UNDEFINED);
        registers[0] = Value::number(2.5);
        let pc = vm
            .run_lane_method(
                &method,
                false,
                super::super::program_store::ProgramId::MAIN,
                &program,
                registers.as_mut_ptr(),
                receiver,
                std::ptr::null(),
                std::ptr::null_mut(),
            )
            .caller_pc()
            .expect("caller exit");
        let instruction = instructions[pc];
        assert_eq!(instruction.op(), Op::Return);
        assert_eq!(
            registers[usize::from(instruction.register_a())],
            Value::number(3.5)
        );
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_own_slot_proofs_preserve_alias_stores_and_receiver_changes() {
    use crate::bytecode::Op;
    let source = include_str!("../../../tests/fixtures/own-slot-proofs.js");
    let typescript = source
        .replace(
            "function readPair(node)",
            "function readPair(node: {left: number, right: number}): number",
        )
        .replace(
            "function update(value)",
            "function update(value: number): number",
        );
    for program in [
        Engine::specialize(source, "own-slot-proofs.js"),
        Engine::specialize_typescript(&typescript, "own-slot-proofs.ts"),
    ] {
        let program = program.unwrap();
        let mut vm = Vm::new(TestHost::default());
        vm.execute(&program).unwrap();
        let global = |vm: &mut Vm, name| {
            let atom = vm.intern_atom(name);
            vm.own_property(vm.realm.globals, atom).unwrap()
        };
        let packed = global(&mut vm, "packed");
        let arena = global(&mut vm, "arena");
        let wider = global(&mut vm, "wider");
        for name in ["readPair", "reassigned", "joined", "update"] {
            let id = program
                .functions
                .iter()
                .position(|body| {
                    body.header()
                        .name
                        .is_some_and(|atom| &program.atoms[atom as usize] == name)
                })
                .unwrap();
            let body = program.function(id);
            let instructions: Vec<_> = body.instructions().collect();
            let method = vm
                .compile_lane_method(
                    &program,
                    id as u32,
                    &|_, _| Vec::new(),
                    &|_| (0, 0),
                    Vec::new(),
                    &[],
                )
                .expect("own-slot native artifact");
            let function = global(&mut vm, name);
            let run = |vm: &mut Vm, receiver, arguments: &[Value]| {
                let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
                for (index, value) in arguments.iter().copied().enumerate() {
                    let register = body
                        .parameter_registers
                        .map(|base| base + index as u16)
                        .or_else(|| body.promoted_register(index as u16))
                        .expect("register parameter");
                    registers[usize::from(register)] = value;
                }
                let pc = vm
                    .run_lane_method(
                        &method,
                        false,
                        super::super::program_store::ProgramId::MAIN,
                        &program,
                        registers.as_mut_ptr(),
                        receiver,
                        std::ptr::null(),
                        std::ptr::null_mut(),
                    )
                    .caller_pc()
                    .expect("caller exit");
                (pc, registers)
            };
            if name != "update" {
                for object in [packed, arena] {
                    for flag in [Value::FALSE, Value::TRUE] {
                        let arguments = [
                            object,
                            if name == "reassigned" { wider } else { arena },
                            flag,
                        ];
                        let expected = vm
                            .call_value(&program, function, Value::UNDEFINED, &arguments)
                            .unwrap();
                        let (pc, registers) = run(
                            &mut vm,
                            Value::UNDEFINED,
                            &arguments[..usize::from(body.params)],
                        );
                        assert_eq!(
                            instructions[pc].op(),
                            Op::Return,
                            "{name} left at {pc}: {instructions:?}"
                        );
                        assert_eq!(
                            registers[usize::from(instructions[pc].register_a())],
                            expected
                        );
                    }
                }
                if name == "readPair" {
                    let effects = vm.intern_atom("effects");
                    for (name, expected, count) in
                        [("getter", 23, 1), ("proxy", 27, 2), ("extras", 10, 0)]
                    {
                        let object = global(&mut vm, name);
                        let before = vm
                            .own_property(vm.realm.globals, effects)
                            .unwrap()
                            .as_int()
                            .unwrap();
                        let (pc, _) = run(&mut vm, Value::UNDEFINED, &[object]);
                        assert_eq!(
                            instructions[pc].op(),
                            Op::GetField,
                            "{name} leaves before the first read"
                        );
                        assert_eq!(
                            vm.own_property(vm.realm.globals, effects),
                            Some(Value::integer(before))
                        );
                        assert_eq!(
                            vm.call_value(&program, function, Value::UNDEFINED, &[object])
                                .unwrap(),
                            Value::integer(expected)
                        );
                        assert_eq!(
                            vm.own_property(vm.realm.globals, effects),
                            Some(Value::integer(before + count))
                        );
                    }
                }
                continue;
            }
            let left = vm.intern_atom("left");
            let right = vm.intern_atom("right");
            for object in [packed, arena] {
                for value in [Value::integer(5), Value::integer(7)] {
                    let before = vm.own_property(object, left).unwrap().as_number().unwrap();
                    let other = vm.own_property(object, right).unwrap().as_number().unwrap();
                    let expected = Value::number(before + value.as_number().unwrap() + other);
                    let (pc, registers) = run(&mut vm, object, &[value]);
                    assert_eq!(
                        instructions[pc].op(),
                        Op::Return,
                        "alias store left at {pc}"
                    );
                    assert_eq!(
                        registers[usize::from(instructions[pc].register_a())],
                        expected,
                        "a layout proof must not snapshot writable packed contents"
                    );
                    assert_eq!(vm.own_property(object, left), Some(value));
                }
            }
            let (pc, _) = run(&mut vm, packed, &[Value::number(0.5)]);
            assert!(
                matches!(
                    instructions[pc].op(),
                    Op::SetThisField | Op::SetThisFieldStrict
                ),
                "leave before packed storage widens, after proving its first read"
            );
            assert_eq!(vm.own_property(packed, left), Some(Value::integer(7)));
            assert_eq!(
                vm.call_value(&program, function, packed, &[Value::number(0.5)])
                    .unwrap(),
                Value::number(9.5)
            );
            let (pc, registers) = run(&mut vm, packed, &[Value::number(1.5)]);
            assert_eq!(
                instructions[pc].op(),
                Op::Return,
                "the same artifact admits the new arena layout"
            );
            assert_eq!(
                registers[usize::from(instructions[pc].register_a())],
                Value::number(4.0)
            );
        }
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn native_own_stores_share_barriers_and_exact_fallback() {
    use crate::bytecode::Op;
    let source = include_str!("../../../tests/fixtures/own-store-proof.js");
    let typescript = source
        .replace(
            "function write(object, value)",
            "function write(object: {left: number, right: number}, value: number): number",
        )
        .replace(
            "function strictWrite(object, value)",
            "function strictWrite(object: {left: number, right: number}, value: number): number",
        );
    for program in [
        Engine::specialize(source, "own-store-proof.js"),
        Engine::specialize_typescript(&typescript, "own-store-proof.ts"),
    ] {
        let program = program.unwrap();
        let mut vm = Vm::new(TestHost::default());
        vm.execute(&program).unwrap();
        let global = |vm: &mut Vm, name| {
            let atom = vm.intern_atom(name);
            vm.own_property(vm.realm.globals, atom).unwrap()
        };
        let left = vm.intern_atom("left");
        let effects = vm.intern_atom("effects");
        for name in ["updateAlias", "write", "strictWrite"] {
            let id = program
                .functions
                .iter()
                .position(|body| {
                    body.header()
                        .name
                        .is_some_and(|atom| &program.atoms[atom as usize] == name)
                })
                .unwrap();
            let body = program.function(id);
            let instructions: Vec<_> = body.instructions().collect();
            let function = global(&mut vm, name);
            let run = |vm: &mut Vm,
                       body: &crate::bytecode::Function,
                       method: &crate::vm::engine_types::LaneMethod,
                       object,
                       value| {
                let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
                for (index, value) in [object, value].into_iter().enumerate() {
                    let register = body
                        .parameter_registers
                        .map(|base| base + index as u16)
                        .or_else(|| body.promoted_register(index as u16))
                        .unwrap();
                    registers[usize::from(register)] = value;
                }
                let pc = vm
                    .run_lane_method(
                        method,
                        false,
                        super::super::program_store::ProgramId::MAIN,
                        &program,
                        registers.as_mut_ptr(),
                        Value::UNDEFINED,
                        std::ptr::null(),
                        std::ptr::null_mut(),
                    )
                    .caller_pc()
                    .expect("caller exit");
                (pc, registers)
            };
            let method = vm
                .compile_lane_method(
                    &program,
                    id as u32,
                    &|_, _| Vec::new(),
                    &|_| (0, 0),
                    Vec::new(),
                    &[],
                )
                .unwrap_or_else(|| panic!("native {name}: {instructions:?}"));
            for object_name in ["packed", "arena"] {
                let object = global(&mut vm, object_name);
                let before = vm.own_property(object, left).unwrap().as_number().unwrap();
                let right = vm.intern_atom("right");
                let other = vm.own_property(object, right).unwrap().as_number().unwrap();
                let (pc, registers) = run(&mut vm, body, &method, object, Value::integer(7));
                assert_eq!(
                    instructions[pc].op(),
                    Op::Return,
                    "{name}({object_name}) left at {pc}"
                );
                assert_eq!(vm.own_property(object, left), Some(Value::integer(7)));
                let expected = if name == "updateAlias" {
                    Value::number(before + 7.0 + other)
                } else {
                    Value::integer(7)
                };
                assert_eq!(
                    registers[usize::from(instructions[pc].register_a())],
                    expected
                );
            }
            if name == "updateAlias" {
                continue;
            }
            for object_name in ["accessor", "readonly", "proxy"] {
                let object = global(&mut vm, object_name);
                let before = vm.own_property(vm.realm.globals, effects).unwrap();
                let (pc, _) = run(&mut vm, body, &method, object, Value::integer(3));
                assert!(
                    matches!(instructions[pc].op(), Op::SetField | Op::SetFieldStrict),
                    "{object_name} leaves before writing"
                );
                assert_eq!(vm.own_property(vm.realm.globals, effects), Some(before));
                let result = vm.call_value(
                    &program,
                    function,
                    Value::UNDEFINED,
                    &[object, Value::integer(3)],
                );
                assert_eq!(
                    result.is_err(),
                    name == "strictWrite" && object_name == "readonly"
                );
                let increment = match object_name {
                    "accessor" => 3,
                    "proxy" => 1,
                    _ => 0,
                };
                assert_eq!(
                    vm.own_property(vm.realm.globals, effects),
                    Some(Value::integer(before.as_int().unwrap() + increment))
                );
            }
            // A marked owner must use the logged helper. Recompile after GC may
            // renumber shapes, then create a young value with no independent root.
            vm.collect_now(&program);
            vm.collect_now(&program);
            let object = global(&mut vm, "arena");
            vm.call_value(
                &program,
                function,
                Value::UNDEFINED,
                &[object, Value::integer(7)],
            )
            .unwrap();
            let method = vm
                .compile_lane_method(
                    &program,
                    id as u32,
                    &|_, _| Vec::new(),
                    &|_| (0, 0),
                    Vec::new(),
                    &[],
                )
                .unwrap();
            let marked = |vm: &Vm, object: Value| {
                let layout = crate::heap::NATIVE_OBJECT_LAYOUT;
                let id = object.direct_object_index().unwrap() as usize;
                let (blocks, count) = vm.heap.native_object_mark_blocks();
                let block = id / layout.mark_records_per_block;
                assert!(block < count);
                let within = id % layout.mark_records_per_block;
                let offset = block * layout.mark_block_size
                    + layout.mark_offset
                    + (within / layout.mark_word_bits) * std::mem::size_of::<u64>();
                // SAFETY: the rooted live record names an initialized mark block;
                // the authoritative layout derives aligned bitmap offsets.
                let word = unsafe { blocks.add(offset).cast::<u64>().read() };
                word & (1 << (within % layout.mark_word_bits)) != 0
            };
            assert!(
                marked(&vm, object),
                "the first heap write must require logging"
            );
            let numeric = program
                .functions
                .iter()
                .position(|body| {
                    body.header()
                        .name
                        .is_some_and(|atom| &program.atoms[atom as usize] == "writeNumber")
                })
                .unwrap();
            let numeric_function = global(&mut vm, "writeNumber");
            vm.call_value(
                &program,
                numeric_function,
                Value::UNDEFINED,
                &[object, Value::number(1.5)],
            )
            .unwrap();
            let numeric_body = program.function(numeric);
            let numeric_method = vm
                .compile_lane_method(
                    &program,
                    numeric as u32,
                    &|_, _| Vec::new(),
                    &|_| (0, 0),
                    Vec::new(),
                    &[],
                )
                .unwrap();
            for value in [
                Value::integer(7),
                Value::number(1.5),
                Value::number(-0.0),
                Value::number(f64::NAN),
                Value::number(f64::INFINITY),
            ] {
                let (pc, _) = run(&mut vm, numeric_body, &numeric_method, object, value);
                assert_eq!(
                    numeric_body.instructions().nth(pc).unwrap().op(),
                    Op::Return,
                    "verified Number store must remain native"
                );
                let stored = vm.own_property(object, left).unwrap().as_number().unwrap();
                let expected = value.as_number().unwrap();
                assert!(
                    stored.to_bits() == expected.to_bits()
                        || (stored.is_nan() && expected.is_nan())
                );
                assert!(
                    marked(&vm, object),
                    "Number stores must not consume the reference barrier"
                );
            }
            let child = vm.heap.alloc_object(crate::heap::Object::new(Value::NULL));
            let (pc, registers) = run(&mut vm, body, &method, object, child);
            assert_eq!(
                instructions[pc].op(),
                Op::Return,
                "a heap write remains native with the logged helper"
            );
            assert_eq!(registers[usize::from(instructions[pc].register_a())], child);
            assert_eq!(vm.own_property(object, left), Some(child));
            assert!(
                !marked(&vm, object),
                "the shared barrier records and unmarks its owner"
            );
            vm.collect_slow(&program, false);
            assert!(
                vm.heap.object_record(child).is_some(),
                "the stored young value survives collection"
            );
            // Restore the Number fixture for the next function's oracle.
            vm.call_value(
                &program,
                function,
                Value::UNDEFINED,
                &[object, Value::integer(7)],
            )
            .unwrap();
        }
        let object = global(&mut vm, "methodOwner");
        let invoke = global(&mut vm, "invoke");
        assert_eq!(
            vm.call_value(&program, invoke, Value::UNDEFINED, &[object])
                .unwrap(),
            Value::integer(1)
        );
        // This frontend's Call site uses its lane cache. Install a valid legacy
        // method entry explicitly to exercise the shared atom-admission policy.
        let original = vm.own_property(object, left).unwrap();
        let shape = vm.heap.object_record(object).unwrap().shape();
        let target = vm.call_target(original).unwrap();
        let slot = vm.shape_slot(shape, left).unwrap() as u16;
        let site = vm.method_caches.len();
        vm.method_caches.push([super::super::EMPTY_METHOD_CACHE; 2]);
        vm.record_method_cache(
            site,
            MethodCache {
                shape,
                atom: left,
                proto: object,
                callee: original,
                guard: super::super::MethodGuard {
                    owner: object,
                    owner_shape: shape,
                    slot,
                    depth: 0,
                },
                target: Some(target),
            },
        );
        assert!(vm.method_caches_may_name(left));
        let id = program
            .functions
            .iter()
            .position(|body| {
                body.header()
                    .name
                    .is_some_and(|atom| &program.atoms[atom as usize] == "write")
            })
            .unwrap();
        let body = program.function(id);
        let method = vm
            .compile_lane_method(
                &program,
                id as u32,
                &|_, _| Vec::new(),
                &|_| (0, 0),
                Vec::new(),
                &[],
            )
            .unwrap();
        let replacement = global(&mut vm, "replacement");
        let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
        for (index, value) in [object, replacement].into_iter().enumerate() {
            let register = body
                .parameter_registers
                .map(|base| base + index as u16)
                .or_else(|| body.promoted_register(index as u16))
                .unwrap();
            registers[usize::from(register)] = value;
        }
        let pc = vm
            .run_lane_method(
                &method,
                false,
                super::super::program_store::ProgramId::MAIN,
                &program,
                registers.as_mut_ptr(),
                Value::UNDEFINED,
                std::ptr::null(),
                std::ptr::null_mut(),
            )
            .caller_pc()
            .expect("caller exit");
        assert_eq!(body.instructions().nth(pc).unwrap().op(), Op::SetField);
        assert_eq!(
            vm.own_property(object, left),
            Some(original),
            "method invalidation happens before the write"
        );
        let write = global(&mut vm, "write");
        vm.call_value(&program, write, Value::UNDEFINED, &[object, replacement])
            .unwrap();
        assert_eq!(
            vm.call_value(&program, invoke, Value::UNDEFINED, &[object])
                .unwrap(),
            Value::integer(2)
        );
    }
}
