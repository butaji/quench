//! VM regressions: default osr and loops.

use super::*;

/// The `source` text of `default_osr_keeps_self_contained_loop_regions`.
const DEFAULT_OSR_KEEPS_SELF_CONTAINED_LOOP_REGIONS_SOURCE: &str = r#"
        const invocations=96;
        globalThis.effects=0;
        function pipe(){
            globalThis.effects++;
            let value=7;
            for(let i=0;i<4000;i=(i+1)|0)value=(value+i)|0;
            globalThis.effects++;
            return value;
        }
        let result;
        for(let pass=0;pass<invocations;pass++)result=pipe();
        globalThis.answer=result;
        globalThis.expectedEffects=2*invocations;
    "#;

#[test]
fn default_osr_keeps_self_contained_loop_regions() {
    let source = DEFAULT_OSR_KEEPS_SELF_CONTAINED_LOOP_REGIONS_SOURCE;
    let program = Engine::specialize(source, "default-osr-region-priority.js").unwrap();
    let mut answers = Vec::new();
    for mode in [
        crate::ExecutionMode::Interpreted,
        crate::ExecutionMode::Compiled,
    ] {
        answers.push(run_self_contained_regions(&program, mode));
    }
    assert_eq!(answers[0], answers[1]);
}

/// Runs the self-contained loop regions under `mode`, checks their effects, and returns `answer`.
fn run_self_contained_regions(
    program: &crate::ResidualProgram,
    mode: crate::ExecutionMode,
) -> Value {
    let mut vm = Vm::new(TestHost::default());
    vm.set_execution_mode(mode);
    #[cfg(not(quench_profiled))]
    vm.programs.enable_js_jit_diagnostics();
    vm.execute(program).unwrap();
    let global = vm.realm.globals;
    let answer = vm.intern_atom("answer");
    let effects = vm.intern_atom("effects");
    let expected = vm.intern_atom("expectedEffects");
    let result = vm.own_property(global, answer).unwrap();
    assert_eq!(
        vm.own_property(global, effects),
        vm.own_property(global, expected)
    );
    #[cfg(not(quench_profiled))]
    if mode == crate::ExecutionMode::Compiled {
        assert_pipe_region_runs(&mut vm, program);
    }
    result
}

/// The `pipe` loop region of the compiled run runs natively and keeps priority over its body.
#[cfg(not(quench_profiled))]
fn assert_pipe_region_runs(vm: &mut Vm, program: &crate::ResidualProgram) {
    let id = function_named(program, "pipe");
    let view = vm
        .programs
        .views_in_lane(super::super::program_store::ProgramId::MAIN)
        .unwrap()
        .get(id)
        .and_then(super::super::program_store::derived_lane_view)
        .unwrap();
    let osr = view.osr_diagnostics();
    assert!(
        osr.currently_compiled_sites > 0 && osr.native_region_runs > 0,
        "loop region must run: {osr:?}"
    );
    assert!(
        view.tier()
            .body_stats
            .report(0, view.body_state_in_lane(), &|_, _| None)
            .is_none(),
        "a self-contained region keeps priority over its lane body"
    );
}

/// The `source` text of `native_countdown_keeps_dynamic_starts_and_exit_values_exact`.
const NATIVE_COUNTDOWN_KEEPS_DYNAMIC_STARTS_AND_EXIT_VALUES_EXACT_SOURCE: &str = r#"
        function count(start,bound){
            start=start|0;bound=bound|0;
            let i=start,total=0;
            for(;i<bound;i=(i+1)|0)total=(total+1)|0;
            return total+':'+i;
        }
        for(let pass=0;pass<1000;pass++)count(7,2007);
        for(const pair of [[-2147483648,-2147483645],[-2,2],[2147483644,2147483647],
            [7,7],[8,7]])print(count(pair[0],pair[1]));
    "#;

#[test]
fn native_countdown_keeps_dynamic_starts_and_exit_values_exact() {
    let source = NATIVE_COUNTDOWN_KEEPS_DYNAMIC_STARTS_AND_EXIT_VALUES_EXACT_SOURCE;
    let program = Engine::specialize(source, "dynamic-countdown.js").unwrap();
    let mut results = Vec::new();
    for mode in [
        crate::ExecutionMode::Interpreted,
        crate::ExecutionMode::Compiled,
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        vm.set_execution_mode(mode);
        #[cfg(not(quench_profiled))]
        vm.programs.enable_js_jit_diagnostics();
        vm.execute(&program).unwrap();
        #[cfg(not(quench_profiled))]
        if mode == crate::ExecutionMode::Compiled {
            let view = vm
                .programs
                .views_in_lane(super::super::program_store::ProgramId::MAIN)
                .unwrap()
                .get(1)
                .and_then(super::super::program_store::derived_lane_view)
                .unwrap();
            assert!(
                view.osr_diagnostics().native_region_runs > 0,
                "the signed boundary cases need native execution"
            );
        }
        results.push(output.borrow().clone());
    }
    assert_eq!(results[0], results[1]);
    assert_eq!(
        results[1],
        ["3:-2147483645", "4:2", "3:2147483647", "0:7", "0:8"]
    );
}

/// The program source of `default_osr_proves_the_whole_inlined_guest_call_depth`.
const DEFAULT_OSR_PROVES_THE_WHOLE_INLINED_GUEST_CALL_DEPTH_SOURCE: &str = r#"(function(){
        function leaf(x){return (x+1)|0;}
        const object={calls:0,leaf,outer(x){this.calls=this.calls+1;return this.leaf(x);}};
        let error='none';
        try{
            for(let i=0;i<4000;i=(i+1)|0){
                if(i===1200){shrink();continue;}
                object.outer(i);
            }
        }catch(e){error=e.name;}
        globalThis.answer=error;
        globalThis.calls=object.calls;
    })();"#;

#[test]
fn default_osr_proves_the_whole_inlined_guest_call_depth() {
    const TEST_GUEST_LIMIT: usize = 64;
    type Limit = RefCell<Option<crate::stack::GuestCallLimitGuard>>;
    fn shrink(
        context: &mut crate::NativeContext<'_>,
        _: crate::RootId,
        _: &[crate::RootId],
    ) -> Result<crate::RootId, crate::RootedError> {
        let active = TEST_GUEST_LIMIT - crate::stack::GuestCallGuard::remaining();
        // Leave one activation for the parent; its child needs another.
        *context.host_as::<TestHost>().state::<Limit>().borrow_mut() =
            Some(crate::stack::GuestCallLimitGuard::enter(active + 1));
        Ok(context.undefined())
    }
    let source = DEFAULT_OSR_PROVES_THE_WHOLE_INLINED_GUEST_CALL_DEPTH_SOURCE;
    let program = Engine::specialize(source, "osr-depth-budget.js").unwrap();
    let mut answers = Vec::new();
    for mode in [
        crate::ExecutionMode::Interpreted,
        crate::ExecutionMode::Compiled,
    ] {
        let _limit = crate::stack::GuestCallLimitGuard::enter(TEST_GUEST_LIMIT);
        let limit = Rc::new(Limit::new(None));
        let host = TestHost::default()
            .with_state(limit.clone())
            .with_natives(crate::host_functions![global "shrink" (0) => shrink]);
        let mut vm = Vm::new(host);
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
        drop(limit.borrow_mut().take());
        let global = vm.realm.globals;
        let answer = vm.intern_atom("answer");
        let calls = vm.intern_atom("calls");
        let error = vm
            .own_property(global, answer)
            .and_then(|value| vm.heap.string(value))
            .unwrap()
            .to_string();
        answers.push((error, vm.own_property(global, calls).unwrap()));
    }
    assert_eq!(answers[0], answers[1]);
    assert_eq!(answers[1], ("RangeError".into(), Value::integer(1201)));
}

#[test]
fn lane_bodies_join_unboxed_parameters_that_a_field_read_proves_objects() {
    // `x` is an int32 or float parameter on some entries and an object on others: the unit
    // joins its unboxed view with the object proof of `x['a']` and must keep lowering
    // without a tagged view for it (it once reached an unreachable arm).
    let source = r#"
      function f1(x, y, i) { let s = 0; let k = i & 7; for (let j = 0; j < 5; j++) s = (s + ((((x|0) != (x*y)) + (x)['a']) || ((y?(x*y):k) != (3 ^ (x%5))))); return s; }
      function P(v) { this.v = v; }
      const A = [-3, new P(3), 1.5, NaN, [1, 2, 3]], B = [1.5, -2147483648, { a: 1 }, 7, null];
      let h = 0;
      for (let i = 0; i < 3500; i++) { try { h = (h * 31 + String(f1(A[i % 5], B[(i >> 1) % 5], i)).length) | 0; } catch (e) { h = (h * 31 + 1) | 0; } }
      print(h);
    "#;
    let run = |tiers: bool| {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        if tiers {
            vm.programs.enable_js_lane_methods();
        }
        let program = Engine::specialize(source, "tagged-view-join.js").unwrap();
        vm.execute(&program).unwrap();
        output.borrow().clone()
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn fallback_descriptor_edges_follow_their_owner_lifetime() {
    use super::super::{DEFAULT_PROPERTY_ATTRIBUTES, property_key::PropertyKey};
    use crate::heap::Cell;
    let program = Engine::specialize("", "descriptor-owner.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    let owner = vm.heap.alloc_array(crate::heap::ArrayObject::new(
        Vm::empty_object(Value::NULL),
        Vec::new(),
    ));
    let setter = vm.native_with_env(Native::Object, owner);
    let owner_weak = vm.heap.weak_handle(owner).unwrap();
    let setter_weak = vm.heap.weak_handle(setter).unwrap();
    let key = PropertyKey::string(vm.intern_atom("0"));
    vm.set_property_attributes(
        owner,
        key,
        super::super::PropertyAttributes {
            accessor: true,
            setter: Some(setter),
            ..DEFAULT_PROPERTY_ATTRIBUTES
        },
    );
    let root = vm.heap.root(owner);
    vm.collect_now(&program);
    assert_eq!(vm.heap.weak_value(owner_weak), Some(owner));
    assert_eq!(vm.heap.weak_value(setter_weak), Some(setter));
    assert!(vm.heap.release_root(root));
    let map = vm.heap.alloc(Cell::WeakMap {
        object: Box::new(Vm::empty_object(Value::NULL)),
        entries: Box::default(),
    });
    let map_key = vm.object();
    if let Some(Cell::WeakMap { entries, .. }) = vm.heap.get_mut(map) {
        entries.insert((map_key, owner));
    }
    let map_root = vm.heap.root(map);
    let key_root = vm.heap.root(map_key);
    vm.collect_now(&program);
    assert_eq!(vm.heap.weak_value(owner_weak), Some(owner));
    assert_eq!(vm.heap.weak_value(setter_weak), Some(setter));
    assert!(vm.heap.release_root(key_root));
    vm.collect_now(&program);
    assert!(vm.heap.weak_value(owner_weak).is_none());
    assert!(vm.heap.weak_value(setter_weak).is_none());
    assert!(!vm.descriptors.contains_key(&(owner, key)));
    assert!(vm.heap.release_root(map_root));
}

#[test]
fn lane_for_in_exit_runs_the_move_fused_into_its_exit_jump() {
    // A long body keeps the loop's exit an unthreaded `Jump` (its targets outgrow the narrow
    // immediate during rewriting), which the lane fuses with the callee `Move` it lands on;
    // leaving the loop must still run that move (babel-wtb: `makePredicate is not a function`).
    let padding = "x = x + 1;\n".repeat(3000);
    let source = format!(
        "function run() {{ function pick(v) {{ return v + 1; }} var x = 0;\n{padding}\
         var keys = {{ a: 1, b: 2, c: 3 }}, total = 0;\n\
         for (var key in keys) {{ total += keys[key]; }}\n\
         return pick(total); }}\n\
         var out = 0; for (var i = 0; i < 300; i++) out += run();\n\
         var result = String(out);"
    );
    assert_eq!(global_text(&source, "result"), "2100");
}

#[test]
fn hot_loop_keeps_branch_table_entries_as_jumps() {
    // A string switch enters its cases through a table of jump records; a `continue` case
    // makes one a loop's backward jump. The loop tier must not install its site on that
    // record, whose offset the table reads (babel-minify-wtb under --jit: SIGSEGV).
    let program = Engine::specialize(
        "var states = ['a', 'b', 'c', 'd'];\n\
         function run(n) { var i = 0, total = 0;\n\
           while (i < n) { switch (states[i++ & 3]) {\n\
             case 'a': total += 1; continue; case 'b': total += 2; continue;\n\
             case 'c': continue; case 'd': total += 4; continue; case 'e': return -1; } }\n\
           return total; }\n\
         var out = 0; for (var k = 0; k < 2000; k++) out += run(1000);\n\
         var result = String(out);",
        "branch-table-loop.js",
    )
    .unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    vm.execute(&program).unwrap();
    let name = vm.intern_atom("result");
    let value = vm.own_property(vm.realm.globals, name).unwrap();
    assert_eq!(vm.to_string(&program, value).unwrap(), "3500000");
}

#[test]
#[cfg(not(quench_profiled))]
fn inlined_nested_field_uses_callee_register_coordinates() {
    // GetField + SetThisField fuses into a site whose register zero belongs to read.
    // The caller's register zero is the numeric count, never an object entry input.
    let source = r#"
        function Owner(){this.scratch=0;}
        Owner.prototype.read=function(node){this.scratch=node.value;return this.scratch;};
        Owner.prototype.sum=function sum(count,node){let total=0;for(let i=0;i<count;i=(i+1)|0)total+=this.read(node);return total;};
        let owner=new Owner();
        let node={value:3};
        print(owner.sum(10000,node));
        node.value=7;print(owner.sum(10,node));
        let marker={},effects=0;
        Object.defineProperty(node,'value',{get(){effects++;throw marker;}});
        try{owner.sum(10,node);}catch(error){print(error===marker);}
        print(effects);
    "#;
    let program = Engine::specialize(source, "inlined-nested-field.js").unwrap();
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.set_memory_policy(crate::MemoryPolicy::Throughput);
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    vm.programs.enable_js_jit_diagnostics();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["30000", "70", "true", "1"]);
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_single_activation_hot_loop_keeps_its_result() {
    assert_lane_matches_interpreter(
        r#"
      function sum(count) {
        let total = 0;
        for (let index = 0; index < count; index++) total += index;
        return total;
      }
      var result = sum(1000);
      if (result !== 499500) throw Error('loop result');
    "#,
        "js-jit-general-single-activation-loop.js",
        &["result"],
    );
}

#[test]
#[cfg(not(quench_profiled))]
fn native_chain_append_completes_without_a_store_handoff() {
    use crate::bytecode::Op;
    let program = Engine::specialize(
        include_str!("../../../tests/fixtures/own-store-proof.js"),
        "own-store-chain.js",
    )
    .unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    let id = function_named(&program, "append");
    let body = program.function(id);
    let instructions: Vec<_> = body.instructions().collect();
    assert!(
        instructions
            .iter()
            .any(|instruction| instruction.op() == Op::SetField)
    );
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
    for (head_name, item_name) in [("head", "item"), ("arenaHead", "arenaItem")] {
        check_append_leaves_at_return(&mut vm, &program, &method, id, head_name, item_name);
    }
}

/// Runs `append` from the list head `head_name` onto `item_name`, which must leave at its return.
#[cfg(not(quench_profiled))]
fn check_append_leaves_at_return(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    method: &crate::vm::engine_types::LaneMethod,
    id: usize,
    head_name: &str,
    item_name: &str,
) {
    use crate::bytecode::Op;
    let instructions: Vec<_> = program.function(id).instructions().collect();
    let left = vm.intern_atom("left");
    let atom = vm.intern_atom(head_name);
    let head = vm.own_property(vm.realm.globals, atom).unwrap();
    let tail = vm.own_property(head, left).unwrap();
    let atom = vm.intern_atom(item_name);
    let item = vm.own_property(vm.realm.globals, atom).unwrap();
    let (pc, registers) = run_append(vm, program, method, id, head, item);
    assert_eq!(
        instructions[pc].op(),
        Op::Return,
        "append leaves at {pc}: {instructions:?}"
    );
    assert_eq!(registers[usize::from(instructions[pc].register_a())], head);
    assert_eq!(vm.own_property(tail, left), Some(item));
    assert_eq!(vm.own_property(item, left), Some(Value::NULL));
}

/// Runs the compiled `append` with `head` as its parameter and `item` as its receiver, and returns
/// the caller exit and the final registers.
#[cfg(not(quench_profiled))]
fn run_append(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    method: &crate::vm::engine_types::LaneMethod,
    id: usize,
    head: Value,
    item: Value,
) -> (usize, Vec<Value>) {
    let body = program.function(id);
    let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
    let parameter = body
        .parameter_registers
        .or_else(|| body.promoted_register(0))
        .unwrap();
    registers[usize::from(parameter)] = head;
    let pc = vm
        .run_lane_method(
            method,
            false,
            super::super::program_store::ProgramId::MAIN,
            program,
            registers.as_mut_ptr(),
            item,
            std::ptr::null(),
            std::ptr::null_mut(),
        )
        .caller_pc()
        .expect("caller exit");
    (pc, registers)
}
