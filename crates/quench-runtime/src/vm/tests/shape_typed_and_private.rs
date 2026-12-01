//! VM regressions: shape typed and private.

use super::*;

#[test]
fn private_elements_live_in_shape_slots_hidden_from_every_key_walk() {
    // Private fields and method brands are shape slots under private keys: no key list,
    // copy or integrity level sees them; a frozen or non-extensible object keeps and gains
    // them; foreign brands still throw; values survive collections.
    let source = "class A { #x = 1; #y; #m() { return this.#x + 10; } get #g() { return this.#x * 2; } set #g(v) { this.#x = v; }\n\
           constructor(v) { this.#y = v; this.pub = 3; } sum() { return this.#x + this.#y + this.#m() + this.#g; }\n\
           bump() { this.#g = this.#x + 1; return this.#x; } static has(o) { return #x in o; } static hasm(o) { return #m in o; } }\n\
         class Base { constructor(o) { return o; } } class Stamp extends Base { #t = 9; static t(o) { return o.#t; } }\n\
         var a = new A(2), out = [a.sum(), a.bump(), A.has(a), A.has({}), A.hasm(a)];\n\
         out.push(JSON.stringify(a), Object.keys(a).join(), Reflect.ownKeys(a).length, Object.getOwnPropertySymbols(a).length);\n\
         Object.freeze(a); out.push(a.bump(), Object.isFrozen(a), A.has({ ...a }));\n\
         var plain = { q: 1 }; new Stamp(plain);\n\
         for (let i = 0; i < 50000; i++) ({ i });\n\
         out.push(Stamp.t(plain), Object.keys(plain).join(), a.sum());\n\
         try { new Stamp(plain); } catch (error) { out.push(error.constructor.name); }\n\
         var result = out.join();";
    assert_eq!(
        global_text(source, "result"),
        "16,2,true,false,true,{\"pub\":3},pub,1,0,3,true,false,9,q,24,TypeError"
    );
}

#[test]
fn json_and_object_keys_read_enumerable_keys_in_own_property_order() {
    // Shape-backed objects skip descriptor objects; order, enumerability, wrapper unboxing
    // and the keys handed to toJSON and replacers stay those of the generic path.
    let source = "var o = { b: 1, 2: 'x', a: 2, 1: 'y', '01': 3, 4294967295: 4 };\n\
         Object.defineProperty(o, 'h', { value: 0, enumerable: false });\n\
         Object.defineProperty(o, 'g', { get() { delete this.z; return 5; }, enumerable: true });\n\
         o.z = 6; delete o.b; o.b = 7;\n\
         var seen = [];\n\
         var replaced = JSON.stringify({ a: [8, { toJSON(k) { return typeof k + k; } }] }, function (k, v) { seen.push(k); return v; });\n\
         var p = new Proxy({ a: 1, b: 2 }, { ownKeys: () => ['b', 'a'], getOwnPropertyDescriptor: (t, k) => ({ value: t[k], enumerable: k !== 'a', configurable: true }) });\n\
         var result = [JSON.stringify(o), Object.keys(o).join(), replaced, seen.join(), JSON.stringify(p), Object.keys(p).join(),\n\
           JSON.stringify([new Number(1), new String('s\"'), new Boolean(false)]), JSON.stringify(o, ['b', 1, 'b'])].join('|');";
    assert_eq!(
        global_text(source, "result"),
        "{\"1\":\"y\",\"2\":\"x\",\"a\":2,\"01\":3,\"4294967295\":4,\"g\":5,\"b\":7}|1,2,a,01,4294967295,g,b|\
         {\"a\":[8,\"string1\"]}|,a,0,1|{\"b\":2}|b|[1,\"s\\\"\",false]|{\"b\":7,\"1\":\"y\"}"
    );
}

#[test]
fn enumerable_key_lists_follow_shape_changes_for_object_keys_and_for_in() {
    // Each shape's enumerable keys are memoized and each loop's snapshot reused: every change
    // a receiver or its prototype takes (a delete, a non-enumerable redefinition, an added key,
    // an enumerable prototype key and its removal) must reach the next Object.keys and for-in.
    let source = r#"var o = { a: 1, b: 2, c: 3 };
var first = []; for (var k in o) first.push(k);
delete o.b;
var afterDelete = []; for (var k in o) afterDelete.push(k);
Object.defineProperty(o, 'c', { enumerable: false });
var afterHide = []; for (var k in o) afterHide.push(k);
o.d = 4;
var afterAdd = []; for (var k in o) afterAdd.push(k);
var keysBefore = Object.keys(o).join();
Object.prototype.inherited = 5;
var inherited = []; for (var k in o) inherited.push(k);
delete Object.prototype.inherited;
var afterProto = []; for (var k in o) afterProto.push(k);
var entries = Object.entries(o).map(function (e) { return e.join(','); }).join(';');
var idx = { b: 1, 2: 'x', a: 2, 1: 'y' };
var idxIn = []; for (var k in idx) idxIn.push(k);
var result = [first.join(), afterDelete.join(), afterHide.join(), afterAdd.join(), keysBefore,
  inherited.join(), afterProto.join(), entries, Object.keys(idx).join(), idxIn.join()].join('|');"#;
    assert_eq!(
        global_text(source, "result"),
        "a,b,c|a,c|a|a,d|a,d|a,d,inherited|a,d|a,1;d,4|1,2,b,a|1,2,b,a"
    );
}

const PRIVATE_SHAPE_SITES_SOURCE: &str = r#"
      const out = [];
      class V {
        #x; #y;
        constructor(x, y) { this.#x = x; this.#y = y; }
        #mag() { return this.#x + this.#y; }
        sum() { return this.#mag(); }
        static x(o) { return o.#x; }
        static has(o) { return #x in o; }
        static hasMag(o) { return #mag in o; }
        static setX(o, v) { o.#x = v; }
      }
      let total = 0;
      for (let i = 0; i < 3000; i++) {
        const v = new V(i, 1);
        V.setX(v, i + 1);
        total += V.x(v) + v.sum();
        if (!V.has(v) || V.has({}) || !V.hasMag(v) || V.hasMag({})) throw Error("in");
      }
      out.push(total);
      try { V.x({}); out.push("leak"); } catch (e) { out.push(e.constructor.name); }
      try { V.prototype.sum.call({}); out.push("leak"); } catch (e) { out.push(e.constructor.name); }
      class Outer {
        #v = "o";
        static inner() { return class Inner { #v = "i"; static read(o) { return o.#v; } }; }
        static read(o) { return o.#v; }
      }
      const I = Outer.inner();
      let w = "";
      for (let i = 0; i < 2000; i++) w = Outer.read(new Outer()) + I.read(new I());
      out.push(w);
      try { I.read(new Outer()); out.push("leak"); } catch (e) { out.push(e.constructor.name); }
      class Base { constructor(o) { return o; } }
      class Stamp extends Base { #t = 7; static t(o) { return o.#t; } }
      const target = { a: 1 };
      new Stamp(target);
      let t = 0;
      for (let i = 0; i < 2000; i++) t += Stamp.t(target);
      out.push(t, Object.keys(target).join(), JSON.stringify(target), Reflect.ownKeys(target).length);
      function make() { return class { #p = 1; static get(o) { return o.#p; } static has(o) { return #p in o; } }; }
      const A = make();
      const a = new A();
      let s = 0;
      for (let i = 0; i < 3000; i++) s += A.get(a) + (A.has(a) ? 1 : 0);
      out.push(s);
      const B = make();
      try { B.get(a); out.push("leak"); } catch (e) { out.push(e.constructor.name); }
      out.push(B.has(a), A.has(a), B.get(new B()));
      let after = 0;
      for (let i = 0; i < 2000; i++) after += V.x(new V(1, 0));
      out.push(after);
      print(out.join("|"));
    "#;

#[test]
fn lane_private_sites_read_by_shape_while_homes_are_unique() {
    // Warm private reads, stores, method reads and `#x in` answer from the receiver's shape
    // while the class owning the name was evaluated once; a second evaluation of a class
    // makes a second home and shares that class's names alone, after which a warmed site of
    // one still refuses an object of the first home's class, and the other classes' sites
    // keep their shapes.
    let source = PRIVATE_SHAPE_SITES_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-private-unique-homes.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "9006000|TypeError|TypeError|oi|TypeError|14000|a|{\"a\":1}|1|6000|TypeError|false|true|1|2000"
        ]
    );
    // `make`'s class was evaluated twice; `V` once, so its sites still read by shape.
    assert!(private_name_unique(&vm, "x"));
    assert!(!private_name_unique(&vm, "p"));
}

/// The `source` text of `typed_shape_edges_preserve_joins_reassignment_and_layout_fallback`.
const TYPED_SHAPE_EDGES_PRESERVE_JOINS_REASSIGNMENT_AND_LAYOUT_FALLBACK_SOURCE: &str = r#"
        var packed={left:3,right:5}, arena={left:3.5,right:5.5};
        var other={right:11,padding:99,left:4}, root={left:3,right:5,next:null};
        root.next=root;
        function read(o, flag) { let n=o.left; if(flag) n+=1; return n+o.right; }
        function joined(o, other, flag) { let n=o.left; if(flag) o=other; return n+o.right; }
        function reload(o, flag) { let n=o.left; if(flag) o=o.next; return n+o.right; }
        function update(o, flag, value) { let n=o.left; if(flag) o.right=value; return n+o.right; }
        function setNext(value) { root.next=value; }
        read(packed,false); read(arena,true);
        joined(packed,packed,false); joined(packed,packed,true);
        reload(root,false); reload(root,true);
        update(packed,false,6); update(packed,true,6);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn typed_shape_edges_preserve_joins_reassignment_and_layout_fallback() {
    use crate::bytecode::Op;
    let source = TYPED_SHAPE_EDGES_PRESERVE_JOINS_REASSIGNMENT_AND_LAYOUT_FALLBACK_SOURCE;
    let typescript = source.replace(
        "function read(o, flag)",
        "function read(o: {left:number,right:number}, flag:boolean): number",
    );
    for program in [
        Engine::specialize(source, "typed-shape-edges.js"),
        Engine::specialize_typescript(&typescript, "typed-shape-edges.ts"),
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
        let other = global(&mut vm, "other");
        let root = global(&mut vm, "root");
        for name in ["read", "joined", "reload", "update"] {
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
                .expect("typed shape artifact");
            let function = global(&mut vm, name);
            let run = |vm: &mut Vm, arguments: &[Value]| {
                let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
                for (index, value) in arguments.iter().copied().enumerate() {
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
                    .settled(&mut registers, &instructions)
                    .expect("caller exit");
                (pc, registers)
            };
            if name == "update" {
                let right = vm.intern_atom("right");
                for value in [Value::integer(7), Value::number(7.5)] {
                    let before = vm.own_property(packed, right).unwrap();
                    let (pc, registers) = run(&mut vm, &[packed, Value::TRUE, value]);
                    if value.as_int().is_some() {
                        assert_eq!(instructions[pc].op(), Op::Return);
                        assert_eq!(
                            registers[usize::from(instructions[pc].register_a())],
                            Value::integer(10)
                        );
                        assert_eq!(vm.own_property(packed, right), Some(value));
                    } else {
                        assert_eq!(instructions[pc].op(), Op::SetField);
                        assert_eq!(
                            vm.own_property(packed, right),
                            Some(before),
                            "exit before storage migration"
                        );
                    }
                }
                continue;
            }
            let cases = match name {
                "read" => vec![
                    (vec![packed, Value::FALSE], true),
                    (vec![arena, Value::TRUE], true),
                    (vec![Value::integer(5), Value::FALSE], false),
                ],
                "joined" => vec![
                    (vec![packed, packed, Value::TRUE], true),
                    (vec![packed, other, Value::FALSE], true),
                    (vec![packed, other, Value::TRUE], false),
                ],
                "reload" => {
                    let (pc, registers) = run(&mut vm, &[root, Value::TRUE]);
                    assert_eq!(instructions[pc].op(), Op::Return);
                    assert_eq!(
                        registers[usize::from(instructions[pc].register_a())],
                        Value::integer(8)
                    );
                    let setter = global(&mut vm, "setNext");
                    vm.call_value(&program, setter, Value::UNDEFINED, &[other])
                        .unwrap();
                    vec![
                        (vec![root, Value::FALSE], true),
                        (vec![root, Value::TRUE], false),
                    ]
                }
                _ => unreachable!(),
            };
            for (arguments, completes) in cases {
                let expected = vm
                    .call_value(&program, function, Value::UNDEFINED, &arguments)
                    .unwrap();
                let (pc, registers) = run(&mut vm, &arguments);
                if completes {
                    assert_eq!(instructions[pc].op(), Op::Return, "{name} at {pc}");
                    assert_eq!(
                        registers[usize::from(instructions[pc].register_a())],
                        expected
                    );
                } else {
                    assert_eq!(instructions[pc].op(), Op::GetField, "{name} at {pc}");
                    let Some(crate::bytecode::FieldLookup::Atom { base, .. }) =
                        instructions[pc].field_lookup()
                    else {
                        panic!("own-field recovery")
                    };
                    let receiver = registers[usize::from(base.register_index().unwrap())];
                    assert_eq!(
                        receiver,
                        if name == "read" {
                            Value::integer(5)
                        } else {
                            other
                        }
                    );
                }
            }
        }
    }
}
