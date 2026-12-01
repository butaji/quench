//! VM regressions: osr field stores.

use super::*;

/// The program source of `shared_osr_stores_guarded_numeric_own_fields_in_a_loop`.
const SHARED_OSR_STORES_GUARDED_NUMERIC_OWN_FIELDS_IN_A_LOOP_SOURCE: &str = r#"
      function fill(item, limit) {
        for (let index = 0; index < limit; index++) {
          item.value = (index + 1) * 0.5;
          item.other = index + 1;
        }
        return limit;
      }
      function fillReference(item, value, limit) {
        for (let index = 0; index < limit; index++) item.reference = value;
        return item.reference === value ? limit : -1;
      }
      const item = { value: 0, other: 0, left: 1, right: 2 };
      const reference = {};
      const referenceTarget = { reference: null, left: 1, right: 2 };
      const frozen = { value: 0, other: 0, left: 1, right: 2 };
      let answer = 0;
      for (let call = 0; call < 80; call++) answer += fill(item, 2000);
      fill(frozen, 3);
      Object.freeze(frozen);
      fill(frozen, 4);
      answer += fillReference(referenceTarget, reference, 2000);
      let setterCalls = 0;
      Object.defineProperty(item, "value", {
        set(value) { setterCalls++; }, configurable: true
      });
      answer += fill(item, 10);
      let proxyCalls = 0;
      const proxyTarget = { value: 0, other: 0, left: 1, right: 2 };
      const proxy = new Proxy(proxyTarget, {
        set(target, key, value) { proxyCalls++; target[key] = value; return true; }
      });
      fill(proxy, 5);
      print(answer + " " + setterCalls + " " + proxyCalls + " " +
        (referenceTarget.reference === reference) + " " + item.other + " " + proxyTarget.other + " " + frozen.other);
    "#;

/// The index of the function named `name` in `program`.
fn function_index_named(program: &crate::bytecode::ResidualProgram, name: &str) -> usize {
    program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap()
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_stores_guarded_numeric_own_fields_in_a_loop() {
    crate::vm::tier_policy::force_admission();
    let source = SHARED_OSR_STORES_GUARDED_NUMERIC_OWN_FIELDS_IN_A_LOOP_SOURCE;
    let program = Engine::specialize(source, "osr-field-store-numeric.js").unwrap();
    let function_id = function_named(&program, "fill");

    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    let mut interpreter = Vm::new(TestHost::writing_to(interpreted_output.clone()));
    interpreter.set_execution_mode(crate::ExecutionMode::Interpreted);
    interpreter.execute(&program).unwrap();

    let compiled_output = Rc::new(RefCell::new(Vec::new()));
    let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
    compiled.set_memory_policy(crate::MemoryPolicy::Throughput);
    compiled.set_execution_mode(crate::ExecutionMode::Compiled);
    compiled.programs.enable_js_jit_diagnostics();
    compiled.execute(&program).unwrap();

    assert_eq!(
        compiled_output.borrow().as_slice(),
        interpreted_output.borrow().as_slice()
    );
    assert_eq!(
        compiled_output.borrow().as_slice(),
        ["162010 10 10 true 10 5 3"]
    );
    let osr = main_osr(&compiled, function_id);
    assert!(
        osr.currently_compiled_sites > 0,
        "field-store loop did not compile: {osr:?}"
    );
    assert!(
        osr.native_region_runs > 0,
        "field-store loop never ran natively: {osr:?}"
    );
    let reference_id = function_named(&program, "fillReference");
    let reference_osr = main_osr(&compiled, reference_id);
    assert!(
        reference_osr.currently_compiled_sites > 0,
        "reference field-store loop did not compile: {reference_osr:?}"
    );
    assert!(
        reference_osr.native_region_runs > 0,
        "reference field-store loop never ran natively: {reference_osr:?}"
    );
}

/// The program source of `shared_osr_keeps_a_mutated_numeric_field_in_ssa`.
const SHARED_OSR_KEEPS_A_MUTATED_NUMERIC_FIELD_IN_SSA_SOURCE: &str = r#"
      function update(item, limit, delta) {
        let total = 0;
        for (let index = 0; index < limit; index++) {
          const before = item.value;
          item.value = before + delta;
          total += item.value;
        }
        return total;
      }
      function aliases(first, second, limit) {
        let total = 0;
        for (let index = 0; index < limit; index++) {
          first.value = first.value + 1;
          total += second.value;
        }
        return total;
      }
      function replace(item, value, limit) {
        let total = 0;
        for (let index = 0; index < limit; index++) {
          total += item.value;
          item.value = value;
        }
        return total;
      }
      const item = { value: 0, left: 1, right: 2 };
      let total = 0;
      for (let call = 0; call < 80; call++) total += update(item, 2000, 1);
      item.value = -0;
      update(item, 1, -0);
      if (!Object.is(item.value, -0)) throw 'field cell signed zero';
      item.value = 2147483647;
      update(item, 3, 0.5);
      if (item.value !== 2147483648.5) throw 'field cell precision';
      let reads = 0, writes = 0, value = 2;
      Object.defineProperty(item, 'value', {
        get() { reads++; return value; },
        set(next) { writes++; value = next; }, configurable: true
      });
      update(item, 3, 1);
      if (reads !== 6 || writes !== 3 || value !== 5) throw 'field cell accessor fallback';
      const aliased = { value: 0, left: 1, right: 2 };
      for (let call = 0; call < 40; call++) {
        const before = aliased.value;
        const answer = aliases(aliased, aliased, 1000);
        if (answer !== before * 1000 + 500500) throw 'field cell receiver alias';
      }
      const replaced = { value: 1, left: 1, right: 2 };
      for (let call = 0; call < 40; call++) replace(replaced, 2, 1000);
      const reference = {};
      replace(replaced, reference, 3);
      if (replaced.value !== reference) throw 'field cell tagged store fallback';
      print(total + ' ' + reads + ' ' + writes + ' ' + value + ' ' + aliased.value);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_keeps_a_mutated_numeric_field_in_ssa() {
    let source = SHARED_OSR_KEEPS_A_MUTATED_NUMERIC_FIELD_IN_SSA_SOURCE;
    let program = Engine::specialize(source, "osr-field-cell.js").unwrap();
    let id = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == "update")
        })
        .unwrap();
    let interpreted = Rc::new(RefCell::new(Vec::new()));
    let mut oracle = Vm::new(TestHost::writing_to(interpreted.clone()));
    oracle.set_execution_mode(crate::ExecutionMode::Interpreted);
    oracle.execute(&program).unwrap();
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.set_memory_policy(crate::MemoryPolicy::Throughput);
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    vm.programs.enable_js_jit_diagnostics();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), interpreted.borrow().as_slice());
    let views = vm
        .programs
        .views_in_lane(super::super::program_store::ProgramId::MAIN)
        .unwrap();
    let diagnostics = views
        .get(id)
        .and_then(super::super::program_store::derived_lane_view)
        .unwrap()
        .osr_diagnostics();
    assert!(
        diagnostics.native_region_runs > 0,
        "mutable field stayed in the lane: {diagnostics:?}"
    );
}

/// The program source of `shared_osr_stores_fields_of_receivers_the_loop_redefines`.
const SHARED_OSR_STORES_FIELDS_OF_RECEIVERS_THE_LOOP_REDEFINES_SOURCE: &str = r#"
      function Node(v) { this.v = v; this.next = null; this.seen = 0; }
      function walk(head) {
        var node = head, total = 0;
        while (node) {
          node.seen = node.v * 2 + 1;
          total = total + node.seen;
          node = node.next;
        }
        return total;
      }
      var head = null;
      for (var i = 0; i < 64; i++) { var n = new Node(i); n.next = head; head = n; }
      var odd = { v: 5, next: null, other: 1, seen: 0 };
      var sum = 0;
      for (var r = 0; r < 400; r++) {
        if (r === 300) { odd.next = head; head = odd; }
        sum = (sum + walk(head)) | 0;
      }
      print(sum + " " + head.seen + " " + odd.seen);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_stores_fields_of_receivers_the_loop_redefines() {
    // A loop walks a list, storing a field of each node it reaches and reading the same name
    // through the node it moved to (V8-v7 Splay's `splay_` rotations): each store goes through
    // the cached store at its instruction and each read sees the current slot; a node of
    // another shape leaves at the store with nothing written.
    let source = SHARED_OSR_STORES_FIELDS_OF_RECEIVERS_THE_LOOP_REDEFINES_SOURCE;
    let program = Engine::specialize(source, "osr-dynamic-store.js").unwrap();
    let interpreted = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted.clone()))
        .execute(&program)
        .unwrap();
    let expected = interpreted.borrow().clone();
    let function_id = function_index_named(&program, "walk");
    for policy in crate::MemoryPolicy::ALL {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
        compiled.programs.enable_js_jit_diagnostics();
        compiled.execute(&program).unwrap();
        assert_eq!(*output.borrow(), expected, "{policy:?}");
        if !super::super::compiled::loop_tier_compiles(policy) {
            continue;
        }
        let osr = main_osr(&compiled, function_id);
        assert!(
            osr.native_region_runs > 0,
            "no native walk under {policy:?}: {osr:?}"
        );
    }
}
