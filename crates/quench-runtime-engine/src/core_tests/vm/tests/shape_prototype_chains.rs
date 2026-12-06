//! VM regressions: shape prototype chains.

use super::*;

/// The `source` text of `prototype_change_on_a_non_prototype_keeps_shape_and_caches_sound`.
const PROTOTYPE_CHANGE_ON_A_NON_PROTOTYPE_KEEPS_SHAPE_AND_CACHES_SOUND_SOURCE: &str = r#"
      function A() {} A.prototype.kind = "a"; A.prototype.who = function() { return "A" + this.n; };
      function B() {} B.prototype.kind = "b"; B.prototype.who = function() { return "B" + this.n; };
      Object.defineProperty(B.prototype, "late", { set(v) { this.seen = v; }, configurable: true });
      function read(o) { return o.kind + o.who() + o.n; }
      function add(o) { o.late = 1; return Object.prototype.hasOwnProperty.call(o, "late"); }
      var out = [];
      for (var i = 0; i < 3; i++) {
        var x = { n: i }, y = { n: i };
        Object.setPrototypeOf(x, A.prototype);
        Object.setPrototypeOf(y, B.prototype);
        out.push(read(x), read(y), add(x), add(y));
        Object.setPrototypeOf(x, B.prototype);
        Object.setPrototypeOf(y, A.prototype);
        out.push(read(x), read(y));
      }
      var array = [];
      Object.setPrototypeOf(array, { length: "inherited" });
      out.push(read2(array));
      print(out.join(","));
      function read2(o) { return o.length; }
    "#;

#[test]
fn prototype_change_on_a_non_prototype_keeps_shape_and_caches_sound() {
    // Two receivers share a shape while their prototypes differ and then swap: every
    // cached load, store, add and method call must follow each receiver's actual chain.
    let source = PROTOTYPE_CHANGE_ON_A_NON_PROTOTYPE_KEEPS_SHAPE_AND_CACHES_SOUND_SOURCE;
    let expected = (0..3)
        .map(|i| format!("aA{i}{i},bB{i}{i},true,false,bB{i}{i},aA{i}{i}"))
        .chain(["0".to_owned()])
        .collect::<Vec<_>>()
        .join(",");
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(source, "prototype-change.js").unwrap();
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), [expected.as_str()], "{mode}");
        let atom = vm.intern_atom("x");
        let x = vm.own_property(vm.core.realm.globals, atom).unwrap();
        let shape = vm.object_data(x).unwrap().shape();
        assert!(
            !vm.shape_is_dictionary(shape),
            "{mode}: receiver keeps a cacheable shape"
        );
    }
}

#[test]
fn inherited_field_proofs_retire_when_a_prototype_on_the_chain_changes() {
    // An inherited read proved through `B.prototype` to `A.prototype` (`Dependencies::
    // prove_inherited`) must see a property `B.prototype` gains, and a new prototype it
    // takes, each of which retires the proof held across the warm loop.
    let source = r#"
(function () {
function A() {} A.prototype.m = function () { return 1; };
function C() {} C.prototype.m = function () { return 5; };
function B() {} B.prototype = Object.create(A.prototype);
var b = new B(), s = 0;
for (var q = 0; q < 3000; q++) s += b.m();
B.prototype.m = function () { return 3; };
for (var q = 0; q < 3000; q++) s += b.m();
delete B.prototype.m;
Object.setPrototypeOf(B.prototype, C.prototype);
for (var q = 0; q < 3000; q++) s += b.m();
print(s);
})();
"#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    assert_eq!(run.outcome.printed, ["27000"]);
}

/// The program source of `index_free_chain_proof_retires_when_a_prototype_gains_an_index`.
const INDEX_FREE_CHAIN_PROOF_RETIRES_WHEN_A_PROTOTYPE_GAINS_AN_INDEX_SOURCE: &str = r#"
(function () {
var log = 0;
function fill(a, n) { for (var i = 0; i < n; i++) a[i] = i; return a; }
for (var q = 0; q < 2000; q++) fill([], 40);
Object.defineProperty(Array.prototype, 5, { set: function (v) { log++; }, configurable: true });
var a = fill([], 40);
var hole = 5 in a;
delete Array.prototype[5];
for (var q = 0; q < 2000; q++) fill([], 40);
Array.prototype[7] = "p";
var b = []; b.length = 9;
var inherited = b[7];
delete Array.prototype[7];
print(log + " " + hole + " " + a.length + " " + inherited + " " + fill([], 40)[7]);
})();
"#;

#[test]
#[cfg(not(quench_profiled))]
fn index_free_chain_proof_retires_when_a_prototype_gains_an_index() {
    // The proof that no prototype holds an array index (`Heap::dependencies`) is held across
    // warm native stores; an index setter, and then an element, on `Array.prototype` each
    // retire it, so the stores after each change take the prototype's index into account.
    let source = INDEX_FREE_CHAIN_PROOF_RETIRES_WHEN_A_PROTOTYPE_GAINS_AN_INDEX_SOURCE;
    let program = Engine::specialize(source, "index-free-chain-proof.js").unwrap();
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    assert_eq!(interpreted_output.borrow().as_slice(), ["1 true 40 p 7"]);
    for policy in quench_runtime::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        compiled.execute(&program).unwrap();
        assert_eq!(
            compiled_output.borrow().as_slice(),
            interpreted_output.borrow().as_slice(),
            "{policy:?}"
        );
    }
}

const PROTOTYPE_VALIDITY_SOURCE: &str = r#"
        class A { m() { return 1; } }
        class B { m() { return 2; } }
        class C extends A {}
        globalThis.a = new A(); globalThis.b = new B(); globalThis.c = new C();
        const fresh = () => ({});
        globalThis.addToB = () => { B.prototype.extra = 1; };
        globalThis.addToC = () => { C.prototype.own = 1; };
        globalThis.addToA = () => { A.prototype.later = 1; };
        globalThis.deleteFromB = () => { delete B.prototype.m; };
        globalThis.defineOnB = () => { Object.defineProperty(B.prototype, 'k', { get() { return 3; } }); };
        globalThis.freezeB = () => { Object.freeze(B.prototype); };
        globalThis.relinkB = () => { Object.setPrototypeOf(B.prototype, fresh()); };
        globalThis.protoWriteC = () => { C.prototype.__proto__ = B.prototype; };
        globalThis.addToObject = () => { Object.prototype.everywhere = 1; };
        globalThis.makeUnrelated = () => { const p = { q: 1 }; const o = Object.create(p); p.r = 2; return o; };
    "#;

/// Per-prototype validity (`heap::ChainCell`): a layout change to one prototype retires only
/// the cells of chains that hold it, so proofs about other prototypes stay proved, while a
/// change anywhere on a proof's chain (an add, a delete, a redefinition, a freeze, a
/// `setPrototypeOf` of a link or a write of `__proto__`) retires it.

#[test]
fn a_prototype_change_retires_only_the_chains_that_hold_it() {
    let (program, mut vm, protos) = prototype_fixture();
    let call = |vm: &mut Vm, name: &str| call_global(vm, &program, name);
    let cells = |vm: &mut Vm| chain_cells(vm, protos);

    let [a, b, c] = cells(&mut vm);
    assert_eq!(
        vm.chain_cell_to_end(protos[0]),
        Some(a),
        "proofs about one chain share its cell"
    );
    call(&mut vm, "makeUnrelated");
    assert!(
        a.holds() && b.holds() && c.holds(),
        "prototypes built elsewhere retire nothing"
    );
    call(&mut vm, "addToB");
    assert!(
        a.holds() && c.holds(),
        "a change to B.prototype keeps the chains without it"
    );
    assert!(!b.holds(), "a change to B.prototype retires its own chain");

    retire_chains_below_b(&mut vm, &program, protos);
    retire_b_chain_changes(&mut vm, &program, protos);
}

fn retire_chains_below_b(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    protos: [Value; 3],
) {
    let [a, b, c] = chain_cells(vm, protos);
    call_global(vm, program, "addToC");
    assert!(
        a.holds() && b.holds(),
        "a change below A.prototype keeps A's chain"
    );
    assert!(!c.holds());

    let [a, b, c] = chain_cells(vm, protos);
    call_global(vm, program, "addToA");
    assert!(b.holds(), "a change to A.prototype keeps B's chain");
    assert!(
        !a.holds() && !c.holds(),
        "a change to A.prototype retires every chain through it"
    );
}

fn retire_b_chain_changes(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    protos: [Value; 3],
) {
    for change in ["deleteFromB", "defineOnB", "relinkB", "freezeB"] {
        let [a, b, c] = chain_cells(vm, protos);
        call_global(vm, program, change);
        assert!(
            a.holds() && c.holds(),
            "{change} keeps the chains without B.prototype"
        );
        assert!(!b.holds(), "{change} retires B.prototype's chain");
    }
}

#[test]
fn prototype_writes_and_retirement_reach_only_the_chains_through_them() {
    let (program, mut vm, protos) = prototype_fixture();
    let call = |vm: &mut Vm, name: &str| call_global(vm, &program, name);
    let cells = |vm: &mut Vm| chain_cells(vm, protos);

    let [a, b, c] = cells(&mut vm);
    call(&mut vm, "protoWriteC");
    assert!(
        a.holds() && b.holds(),
        "relinking C.prototype keeps the chains it left and joined"
    );
    assert!(
        !c.holds(),
        "a `__proto__` write retires the chain of the object written"
    );

    let [a, b, c] = cells(&mut vm);
    call(&mut vm, "addToObject");
    assert!(
        !a.holds() && !b.holds() && !c.holds(),
        "Object.prototype is on every chain"
    );

    let [a, ..] = cells(&mut vm);
    vm.core.heap.dependencies_mut().retire_cells();
    assert!(!a.holds(), "an event no prototype names retires every cell");
}

/// The program of `PROTOTYPE_VALIDITY_SOURCE`, run in a fresh VM, and the prototypes of `a`, `b`
/// and `c` it leaves there.
fn prototype_fixture() -> (quench_runtime::ResidualProgram, Vm, [Value; 3]) {
    let program =
        Engine::specialize(PROTOTYPE_VALIDITY_SOURCE, "prototype-validity-cells.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    let protos = ["a", "b", "c"].map(|name| {
        let object = global_value(&mut vm, name);
        vm.core.heap.object(object).unwrap().proto()
    });
    (program, vm, protos)
}

/// The global `name` of `vm`.
fn global_value(vm: &mut Vm, name: &str) -> Value {
    let atom = vm.intern_atom(name);
    vm.own_property(vm.core.realm.globals, atom).unwrap()
}

/// Calls the global function `name` of `program` in `vm`.
fn call_global(vm: &mut Vm, program: &quench_runtime::ResidualProgram, name: &str) {
    let function = global_value(vm, name);
    vm.call_value(program, function, Value::UNDEFINED, &[])
        .unwrap();
}

/// The chain cell of each of `protos`, an ordinary chain's.
fn chain_cells(vm: &mut Vm, protos: [Value; 3]) -> [quench_runtime::heap::ChainCell; 3] {
    protos.map(|proto| {
        vm.chain_cell_to_end(proto)
            .expect("an ordinary chain has a cell")
    })
}
