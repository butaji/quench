//! VM regressions: lexical binding scopes.

use super::*;

#[test]
fn in_loop_callee_bindings_retire_at_collection_and_heap_reset() {
    let program = Engine::specialize(
        "function make(n) { return function read() { return n; }; } globalThis.kept = make(7);",
        "callee-proof-lifetime.js",
    )
    .unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    let atom = vm.lookup_atom("kept").unwrap();
    for full in [false, true] {
        let callee = vm.own_property(vm.realm.globals, atom).unwrap();
        let target = vm.in_loop_call_target(&program, callee).unwrap();
        assert!(vm.call.targets.iter().any(|entry| entry.callee == callee));
        assert_eq!(
            vm.call_value(&program, callee, Value::UNDEFINED, &[])
                .unwrap(),
            Value::number(7.0)
        );
        vm.collect_slow(&program, full);
        assert!(
            vm.call
                .targets
                .iter()
                .all(|entry| entry.callee.is_undefined())
        );
        let callee = vm.own_property(vm.realm.globals, atom).unwrap();
        let rebound = vm.in_loop_call_target(&program, callee).unwrap();
        assert_eq!((rebound.0, rebound.1), (target.0, target.1));
        assert_eq!(
            vm.call_value(&program, callee, Value::UNDEFINED, &[])
                .unwrap(),
            Value::number(7.0)
        );
    }
    assert_heap_reset_retires_targets(&mut vm, &program);
}

/// Copies the callable identity and environment of `source` into a fresh object. Its arena
/// storage must not be shared with the original function.
fn fresh_function_copy(vm: &mut Vm, source: Value) -> Value {
    let function = vm.heap.function(source).unwrap();
    vm.heap.alloc_function(quench_runtime::heap::FunctionRecord {
        object: Vm::empty_object(function.object.proto()),
        kind: function.kind,
        env: function.env,
    })
}

#[test]
fn retired_callee_bindings_do_not_survive_function_record_reuse() {
    let program = Engine::specialize(
        "globalThis.first = function first() { return 7; }; globalThis.second = function second() { return 9; };",
        "callee-record-reuse.js",
    ).unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    vm.collect_now(&program);
    let first = vm.lookup_atom("first").unwrap();
    let second = vm.lookup_atom("second").unwrap();
    let first = vm.own_property(vm.realm.globals, first).unwrap();
    let second = vm.own_property(vm.realm.globals, second).unwrap();
    let orphan = fresh_function_copy(&mut vm, first);
    let old = vm.in_loop_call_target(&program, orphan).unwrap();
    vm.collect_now(&program);
    assert!(!vm.heap.is_live(orphan), "the binding must remain weak");
    let replacement = fresh_function_copy(&mut vm, second);
    assert_eq!(replacement, orphan, "the swept function locator is reused");
    let new = vm.in_loop_call_target(&program, replacement).unwrap();
    assert_ne!(
        new.1, old.1,
        "the reused locator must resolve its new function"
    );
    assert_eq!(
        vm.call_value(&program, replacement, Value::UNDEFINED, &[])
            .unwrap(),
        Value::number(9.0)
    );
}

/// The `source` text of `strict_assignment_retains_unresolvable_references_through_rhs_effects`.
const STRICT_ASSIGNMENT_RETAINS_UNRESOLVABLE_REFERENCES_THROUGH_RHS_EFFECTS_SOURCE: &str = r#"
      function exercise() {
        'use strict';
        const effects = [];
        function expectReferenceError(action) {
          let caught = false;
          try { action(); } catch (error) { caught = error instanceof ReferenceError; }
          if (!caught) throw new Error('lost unresolvable reference');
        }
        expectReferenceError(() => { freshAssignment = (effects.push('assign'), globalThis.freshAssignment = 5); });
        if (globalThis.freshAssignment !== 5) throw new Error('RHS property overwritten');
        delete globalThis.freshAssignment;
        expectReferenceError(() => { ({freshShorthand} = {get freshShorthand() {effects.push('get'); globalThis.freshShorthand = 6; return 9;}}); });
        if (globalThis.freshShorthand !== 6) throw new Error('getter property overwritten');
        delete globalThis.freshShorthand;
        expectReferenceError(() => { ({freshDefault = (effects.push('default'), globalThis.freshDefault = 7)} = {}); });
        if (globalThis.freshDefault !== 7) throw new Error('default property overwritten');
        delete globalThis.freshDefault;
        expectReferenceError(() => { freshCompound += (effects.push('unexpected'), globalThis.freshCompound = 8); });
        if ('freshCompound' in globalThis) throw new Error('compound RHS executed');
        const cause = {};
        let caught;
        try { freshAbrupt = (() => { effects.push('abrupt'); throw cause; })(); } catch (error) { caught = error; }
        if (caught !== cause) throw new Error('RHS exception replaced');
        if (effects.join(',') !== 'assign,get,default,abrupt') throw new Error('effect order');
      }
      for (let index = 0; index < 40; index++) exercise();
    "#;

#[test]
fn strict_assignment_retains_unresolvable_references_through_rhs_effects() {
    let source = STRICT_ASSIGNMENT_RETAINS_UNRESOLVABLE_REFERENCES_THROUGH_RHS_EFFECTS_SOURCE;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "captured-unresolvable.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "captured-unresolvable.js").unwrap(),
    ] {
        for mode in [
            quench_runtime::ExecutionMode::Interpreted,
            quench_runtime::ExecutionMode::Compiled,
        ] {
            let mut vm = Vm::new(TestHost::default());
            vm.set_execution_mode(mode);
            vm.execute(&program).unwrap();
        }
    }
}

#[test]
fn shorthand_assignment_captures_with_binding_without_reading_its_value() {
    let source = r#"
      function exercise() {
        const effects = [];
        const target = {
          get selected() { effects.push('unexpected read'); return 1; },
          set selected(value) { effects.push('set:' + value); }
        };
        with (target) { ({selected} = { get selected() { effects.push('rhs'); return 5; } }); }
        if (effects.join(',') !== 'rhs,set:5') throw new Error(effects.join(','));
      }
      for (let index = 0; index < 40; index++) exercise();
    "#;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "captured-shorthand.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "captured-shorthand.js").unwrap(),
    ] {
        for mode in [
            quench_runtime::ExecutionMode::Interpreted,
            quench_runtime::ExecutionMode::Compiled,
        ] {
            let mut vm = Vm::new(TestHost::default());
            vm.set_execution_mode(mode);
            vm.execute(&program).unwrap();
        }
    }
}

#[test]
fn strict_terminal_calls_preserve_catch_and_finally_handlers() {
    let source = r#"
      'use strict';
      function bad() { throw 17; }
      function caught() { try { return bad(); } catch (error) { return error + 1; } }
      function nested() {
        try { return bad(); }
        catch (error) { try { return bad(); } catch (inner) { return inner + error; } }
      }
      const events = [];
      function finalized() {
        try { return bad(); }
        catch (error) { return error + 2; }
        finally { events.push('finally'); }
      }
      function nativeError() { try { return JSON.parse(']'); } catch (error) { return error.name; } }
      function protectedCall(fn) { try { return fn(); } catch (error) { return error + 3; } }
      print(JSON.stringify([caught(), nested(), finalized(), nativeError(), protectedCall(bad), events]));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "strict-terminal-handlers.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [r#"[18,34,19,"SyntaxError",20,["finally"]]"#]
    );
}

#[test]
fn environment_window_calls_start_locals_undefined_and_keep_captures() {
    // A function with captured bindings runs in an environment window on each call: its
    // captured parameter and var, and its uncaptured `fresh`, start `undefined` every time
    // (the window's locals are filled, not carried over), and the closure keeps the
    // captures of its own activation. Node agrees.
    let source = "'use strict';\n\
         var result = (() => {\n\
           function make(a, b) {\n\
             var fresh;\n\
             var seen;\n\
             var captured = a + b;\n\
             var reader = () => captured + (seen === undefined ? 0 : 1000);\n\
             var first = reader();\n\
             seen = first;\n\
             return [fresh === undefined, first, reader() === first + 1000 ? 'kept' : 'reset'].join('/');\n\
           }\n\
           var out = [];\n\
           for (var i = 0; i < 4; i++) out.push(make(i, 10));\n\
           return out.join(',');\n\
         })();";
    assert_eq!(
        global_text(source, "result"),
        "true/10/kept,true/11/kept,true/12/kept,true/13/kept"
    );
}

#[test]
fn inner_lexical_bindings_shadow_outer_immutable_captures() {
    let source = "'use strict';\n\
         const a = 1;\n\
         var result = (() => { let a = []; [1, 2].forEach(e => { a = a.concat(e); }); return a.join(); })();";
    assert_eq!(global_text(source, "result"), "1,2");
}

#[test]
fn local_bindings_shadow_captured_function_names_and_constants() {
    // A parameter, var or let inside a nested function shadows the enclosing function
    // expression's name, and a var in a finally block is a function-scoped local.
    let source = "'use strict';\n\
         const n = 0;\n\
         const named = function e() {\n\
           function param(e) { e = 2; return e; }\n\
           function local() { var e; e = 3; return e; }\n\
           function block() { let e; e = 4; return e; }\n\
           return [param(1), local(), block()].join();\n\
         };\n\
         function finallyVar() { try { return 5; } finally { if (true) { var n = 6; } } }\n\
         var result = named() + ',' + finallyVar();\n\
         var message = (() => { try { n = 1; } catch (error) { return error.message; } })();";
    assert_eq!(global_text(source, "result"), "2,3,4,5");
    assert_eq!(
        global_text(source, "message"),
        "Assignment to constant variable."
    );
}

#[test]
fn private_lexical_bindings_survive_ordinary_closures_and_binary_round_trips() {
    let source = r#"
class Mixed {
 #instance=1;static #static=2;
 read(){const object=this;return function(){return [eval('object.#instance'),eval('Mixed.#static')]}}
 static read(object){return eval('#instance in object')}
}
const object=new Mixed(), read=object.read();
if(read().join(',')!=='1,2'||!Mixed.read(object))throw Error('mixed private environment');
class Outer {#outer=3; create(){const outer=this;return class {#inner=4;read(){const inner=this;return function(){return [eval('outer.#outer'),eval('inner.#inner')]}}}}}
const Inner=new Outer().create();
if(new Inner().read()().join(',')!=='3,4')throw Error('outer private environment');
class Negative {#x;read(){return function(){for(const source of ['super.x','super()','return 1','#missing in {}']){let name;try{eval(source)}catch(error){name=error.name}if(name!=='SyntaxError')throw Error('accepted '+source)}}}}
new Negative().read()();
"#;
    for compile in [Engine::specialize, Engine::specialize_unspecialized] {
        let program = compile(source, "private-lexical-bindings.js").unwrap();
        Vm::new(TestHost::default()).execute(&program).unwrap();
        let path = std::env::temp_dir().join(format!(
            "quench-private-lexical-{}-{}",
            std::process::id(),
            program.specialized
        ));
        program.write_binary(&path).unwrap();
        let decoded = quench_runtime::ResidualProgram::read_binary(&path).unwrap();
        Vm::new(TestHost::default()).execute(&decoded).unwrap();
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn lane_hoisted_length_survives_inlined_calls() {
    // A loop's `length` read made once on its entry edge (`invariant_reads`) holds through a
    // body that reads elements and runs an inlined call, as the interpreter's reads do.
    let source = r#"
      function Task(id) { this.id = id; }
      Task.prototype.run = function (x) { return (x + this.id) | 0; };
      function kernel(tasks, n) {
        let s = 0;
        for (let r = 0; r < n; r++) for (let i = 0; i < tasks.length; i++) { const k = tasks[i]; s = (s + k.run(1)) | 0; }
        return s;
      }
      const tasks = []; for (let i = 0; i < 10; i++) tasks.push(new Task(i));
      let total = 0; for (let c = 0; c < 300; c++) total = (total + kernel(tasks, 100)) | 0;
      globalThis.answer = total;
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(1650000.0));
}

/// A heap reset empties every in-loop call target, including the ones the program left behind.
fn assert_heap_reset_retires_targets(vm: &mut Vm, program: &quench_runtime::ResidualProgram) {
    vm.initialize(program).unwrap();
    assert!(
        vm.call
            .targets
            .iter()
            .all(|entry| entry.callee.is_undefined())
    );
}
