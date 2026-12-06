//! VM regressions: method site caches.

use super::*;

#[test]
fn forwarded_construct_plans_retire_when_their_prototype_or_method_changes() {
    // A plan made while hot holds under one dependency: a new method value, a new
    // prototype object and a replaced method each take the next construction off it.
    let source = r#"
      var Class = { create: function () { return function () { this.initialize.apply(this, arguments); }; } };
      var V = Class.create();
      V.prototype = { initialize: function (x, y) { this.x = x; this.y = y; } };
      function make(i) { return new V(i, 2); }
      function run(n) { var s = 0; for (var i = 0; i < n; i++) { var v = make(i); s += v.x + v.y; } return s; }
      function warm() { for (var k = 0; k < 40; k++) { run(300); } }
      var out = [];
      warm(); out.push(run(10));
      V.prototype.initialize = function (x, y) { this.x = x * 10; this.y = y; };
      out.push(run(10));
      warm();
      V.prototype = { initialize: function (x, y) { this.x = -x; this.y = y; } };
      out.push(run(10));
      warm();
      V.prototype.initialize = function (x, y) { this.x = x; this.y = 100; };
      out.push(run(10));
      print(out.join());
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "retiring-construct-plans.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["65,470,-25,1045"]);
}

/// The `source` text of `polymorphic_method_reads_follow_their_holder_hint`.
const POLYMORPHIC_METHOD_READS_FOLLOW_THEIR_HOLDER_HINT_SOURCE: &str = r#"
      function P(late) { this.pos = 1; if (late) this.inTemplate = true; }
      P.prototype.step = function () { return 1; };
      function Q() { this.pos = 1; }
      Q.prototype.step = function () { return 100; };
      var early = new P(false), late = new P(true), other = new Q();
      function read(o) { var f = o.step; return f.call(o); }
      var s = 0, i;
      for (i = 0; i < 400; i++) s += read(i < 100 || i > 300 ? early : late);
      P.prototype.step = function () { return 10; };
      for (i = 0; i < 400; i++) s += read(i & 1 ? early : late);
      for (i = 0; i < 400; i++) s += read(i % 3 ? other : late);
      var shadow = new P(true);
      shadow.step = function () { return 1000; };
      for (i = 0; i < 300; i++) s += read(i & 1 ? shadow : late);
      var moved = new P(false);
      Object.setPrototypeOf(moved, Q.prototype);
      for (i = 0; i < 300; i++) s += read(i & 1 ? moved : early);
      delete P.prototype.step;
      P.prototype.step = function () { return 7; };
      for (i = 0; i < 300; i++) s += read(i & 1 ? early : late);
      print(String(s));
    "#;

#[test]
fn polymorphic_method_reads_follow_their_holder_hint() {
    // A polymorphic read a prototype answered keeps that read, with its value, as its record's
    // hint (`Vm::holder_hint_hit`): receivers of two shapes sharing a prototype, a method
    // replaced on it, another prototype, an own method shadowing it, a receiver moved to
    // another prototype, and a method deleted and added again each read the method the
    // receiver in hand inherits. Expected value is Node's (v26).
    let source = POLYMORPHIC_METHOD_READS_FOLLOW_THEIR_HOLDER_HINT_SOURCE;
    // A store site that cached the prototype's layout before any read marked it writes the
    // method the hint holds, which moves the epoch the hint holds under.
    let stores = r#"
      function P(late) { this.pos = 1; if (late) this.inTemplate = true; }
      var one = function () { return 1; }, two = function () { return 2; };
      function put(p, f) { p.step = f; }
      for (var k = 0; k < 200; k++) put(P.prototype, k & 1 ? one : two);
      var early = new P(false), late = new P(true);
      function read(o) { var f = o.step; return f.call(o); }
      var s = 0, i;
      for (i = 0; i < 400; i++) s += read(i < 100 || i > 300 ? early : late);
      for (i = 0; i < 400; i++) { put(P.prototype, i & 2 ? one : two); s += read(i & 1 ? early : late); }
      print(String(s));
    "#;
    for (source, expected) in [(source, "202440"), (stores, "1000")] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = Engine::specialize(source, "holder-read-hints.js").unwrap();
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), [expected]);
    }
}

#[test]
fn property_sites_past_the_site_space_share_a_site_per_name() {
    // Two passes over a line of sites larger than the 16-bit site space: the reads past the
    // unique sites share one site per name, alternately `a` and `b` of the same shape.
    let sites = usize::from(u16::MAX) + 64;
    let reads = (0..sites)
        .map(|index| {
            if index % 2 == 0 {
                "s += o.a;"
            } else {
                "s += o.b;"
            }
        })
        .collect::<String>();
    let source = format!(
        "var o = {{ a: 1, b: 2 }}; function sum() {{ var s = 0; {reads} return s; }} var total = sum() + sum();"
    );
    let program = Engine::specialize(&source, "site-overflow.js").unwrap();
    assert_eq!(
        program.cache_sites.get(),
        quench_runtime::bytecode::SHARED_UNCACHED_SITE + 1
    );
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    let name = vm.intern_atom("total");
    let total = vm.own_property(vm.core.realm.globals, name).unwrap();
    let expected = 2 * (sites / 2 * 3 + sites % 2);
    assert_eq!(total.as_number(), Some(expected as f64));
}

#[test]
fn name_shared_sites_keep_loads_apart_from_stores() {
    // Past the unique sites, a load of `a` from a read-only field and an inherited getter
    // records entries a store of `a` must not take: the store fails or runs the setter.
    let filler = (0..usize::from(quench_runtime::bytecode::UNIQUE_CACHE_SITES))
        .map(|_| "o.z;")
        .collect::<String>();
    let source = format!(
        "var o = {{ z: 0 }}; function filler() {{ {filler} }}\n\
         var ro = Object.defineProperty({{}}, 'a', {{ value: 5, writable: false }});\n\
         var calls = 0; var proto = {{ get a() {{ return 7; }}, set a(v) {{ calls += v; }} }};\n\
         var child = Object.create(proto);\n\
         function read(x) {{ return x.a; }} function write(x, v) {{ x.a = v; }}\n\
         var seen = '';\n\
         for (var i = 0; i < 4; i++) {{ seen += read(ro) + ',' + read(child) + ';'; write(ro, 9); write(child, 1); }}\n\
         var result = seen + calls + ':' + ro.a + ':' + Object.keys(child).length;"
    );
    let program = Engine::specialize(&source, "name-shared-sites.js").unwrap();
    assert_eq!(
        program.cache_sites.get(),
        quench_runtime::bytecode::SHARED_UNCACHED_SITE + 1
    );
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    let name = vm.intern_atom("result");
    let result = vm.own_property(vm.core.realm.globals, name).unwrap();
    assert_eq!(
        &*vm.to_string(&program, result).unwrap(),
        "5,7;5,7;5,7;5,7;4:5:0"
    );
}

/// The `source` text of `record_receivers_cache_virtual_names_and_inherited_fields_like_ordinary_cells`.
const RECORD_RECEIVERS_CACHE_VIRTUAL_NAMES_AND_INHERITED_FIELDS_LIKE_ORDINARY_CELLS_SOURCE: &str = r#"
      function Collection() { this.elms = [1, 2, 3]; }
      Collection.prototype.size = function () { return this.elms.length; };
      function Base() {}
      Base.prototype.kind = "base";
      function Mid() {}
      Mid.prototype = new Base();
      function Leaf() {}
      Leaf.prototype = new Mid();
      function readSize(x) { return x.size; }
      function readLength(x) { return x.length; }
      function readKind(x) { return x.kind; }
      var collection = new Collection();
      var leaf = new Leaf();
      var holder = { length: "proto-length" };
      var ordinary = Object.create(holder);
      var array = [];
      Object.setPrototypeOf(array, holder);
      var text = new String("abcd");
      Object.setPrototypeOf(text, holder);
      for (var i = 0; i < 3; i++) {
        print(typeof readSize(collection) + " " + collection.size() + " " + readKind(leaf));
        print(readLength(ordinary) + " " + readLength(array) + " " + readLength(text));
      }
      Base.prototype.kind = "changed";
      print(readKind(leaf));
    "#;

#[test]
fn record_receivers_cache_virtual_names_and_inherited_fields_like_ordinary_cells() {
    // Objects built by `new` live in record spaces. Their `size`/`length` reads and fields
    // inherited two prototypes up must reach the same cache tiers as legacy ordinary cells,
    // while exotic receivers sharing a site keep their own `length`.
    let source =
        RECORD_RECEIVERS_CACHE_VIRTUAL_NAMES_AND_INHERITED_FIELDS_LIKE_ORDINARY_CELLS_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "record-virtual-names.js").unwrap();
    vm.execute(&program).unwrap();
    let mut expected = Vec::new();
    for _ in 0..3 {
        expected.push("function 3 base".to_owned());
        expected.push("proto-length 0 4".to_owned());
    }
    expected.push("changed".to_owned());
    assert_eq!(*output.borrow(), expected);
    assert!(
        vm.field_state
            .field_caches
            .iter()
            .any(|cache| cache.holder != NO_FIELD_HOLDER),
        "a prototype-held `size` read on a record receiver filled a holder entry"
    );
    assert!(
        vm.core.heap.dependencies().inherited_count() > 0,
        "a field two prototypes above a record receiver filled the inherited cache"
    );
}

#[test]
fn method_site_serves_colliding_receiver_shapes_and_reads_a_redefined_method_live() {
    // One call site sees four receiver shapes, more than the inline ways hold, so ways collide
    // and the site goes megamorphic; a method redefined after the caches filled is read live.
    // The expectations are Node's.
    let source = r#"
      function A() {} A.prototype.m = function () { return 1; };
      function B() { this.x = 1; } B.prototype.m = function () { return 2; };
      function C() { this.x = 1; this.y = 2; } C.prototype.m = function () { return 3; };
      function D() { this.x = 1; this.y = 2; this.z = 3; } D.prototype.m = function () { return 4; };
      var receivers = [new A(), new B(), new C(), new D()];
      function call(o) { return o.m(); }
      function round() { var s = 0; for (var i = 0; i < 1000; i++) for (var j = 0; j < 4; j++) s += call(receivers[j]); return s; }
      var before = round();
      A.prototype.m = function () { return 10; };
      var redefined = round();
      B.prototype.m = function () { return 20; };
      print([before, redefined, round()].join(" "));
    "#;
    let program = Engine::specialize(source, "method-site-ways.js").unwrap();
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["10000 19000 37000"]);
}

fn names_atom(vm: &Vm, atom: quench_runtime::bytecode::Atom) -> bool {
    vm.field_state
        .method_caches
        .iter()
        .flatten()
        .chain(
            vm.field_state
                .megamorphic_methods
                .iter()
                .flat_map(|set| set.entries[..usize::from(set.len)].iter()),
        )
        .any(|entry| entry.atom == atom)
}

#[test]
fn atom_invalidation_drops_only_the_entries_naming_the_atom() {
    let mut vm = Vm::new(TestHost::default());
    vm.field_state.method_caches = super::super::method_cache::MethodCacheTable::with_empty(6);
    // Sites 0 and 1 name atom 7; site 2 names atoms 7 and 8; site 3 names only 8; site 4
    // grows a megamorphic set naming both.
    vm.record_method_cache(0, method_entry_for_test(1, 7));
    vm.record_method_cache(1, method_entry_for_test(1, 7));
    vm.record_method_cache(2, method_entry_for_test(1, 7));
    vm.record_method_cache(2, method_entry_for_test(2, 8));
    vm.record_method_cache(3, method_entry_for_test(1, 8));
    for shape in 1..=3 {
        vm.record_method_cache(4, method_entry_for_test(shape, 7));
    }
    vm.record_method_cache(4, method_entry_for_test(9, 8));
    vm.invalidate_method_caches_for_atom(7);
    assert!(
        !names_atom(&vm, 7),
        "every entry for the invalidated atom is gone"
    );
    assert!(names_atom(&vm, 8), "entries for other atoms stay");
    assert_eq!(vm.field_state.method_caches[3][0].atom, 8);
    assert_eq!(
        vm.field_state.megamorphic_methods[0].len, 1,
        "the set keeps its entry for atom 8"
    );
    // The atom caches again afterwards, and a second invalidation finds it.
    vm.record_method_cache(0, method_entry_for_test(5, 7));
    assert!(names_atom(&vm, 7));
    vm.invalidate_method_caches_for_atom(7);
    assert!(!names_atom(&vm, 7));
    // An atom no entry names visits nothing.
    vm.invalidate_method_caches_for_atom(99);
    assert!(names_atom(&vm, 8));
}
