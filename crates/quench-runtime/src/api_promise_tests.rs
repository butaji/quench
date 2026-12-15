use super::{Engine, ExecutionRequest, Runtime};
use crate::Host;
use crate::test_host::TestHost;
use std::{cell::RefCell, rc::Rc};

#[test]
fn async_functions_wrap_return_and_throw_in_promises() {
    let host = TestHost::default();
    let view = host.clone();
    let mut runtime = Runtime::new(host);
    let program = Engine::compile(ExecutionRequest::script(
        "async function value() { return 7; } async function fail() { throw 8; } value().then(print); fail().catch(print);",
        "async-functions.js",
    ))
    .unwrap();
    let path = std::env::temp_dir().join(format!("quench-async-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let decoded = crate::ResidualProgram::read_binary(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    runtime.execute(&decoded).unwrap();
    assert_eq!(view.lines().as_slice(), ["7", "8"]);
}

/// `await` of a native promise takes its own reaction while the promise's `constructor` reads as
/// `%Promise%` (`Vm::promise_constructor_is_intrinsic`, proved once) and wraps it in a fresh
/// promise once the read answers something else: the order the lines print in is Node's.
#[test]
fn await_of_native_promise_follows_its_constructor_read() {
    let host = TestHost::default();
    let view = host.clone();
    let mut runtime = Runtime::new(host);
    let program = Engine::compile(ExecutionRequest::script(
        "class Sub extends Promise {} const p = Promise.resolve(1);
         (async () => { await p; await p; print('a'); Object.defineProperty(p, 'constructor', { value: Sub }); await p; print('b'); })();
         Promise.resolve().then(() => print('1')).then(() => print('2')).then(() => print('3')).then(() => print('4')).then(() => print('5'));",
        "await-constructor.js",
    ))
    .unwrap();
    runtime.execute(&program).unwrap();
    assert_eq!(view.lines().as_slice(), ["1", "a", "2", "3", "4", "b", "5"]);
}

/// A host that gives every promise a context and records which are still held.
#[derive(Clone, Default)]
struct PromiseContexts {
    next: Rc<std::cell::Cell<u64>>,
    held: Rc<RefCell<crate::dense_map::FlatMap<u64, ()>>>,
}

impl Host for PromiseContexts {
    // Its tests exercise no lane behaviour (`HostProfile::runs_lane`).
    fn profile(&self) -> crate::HostProfile {
        crate::HostProfile {
            runs_lane: false,
            ..crate::HostProfile::standard()
        }
    }
    fn write_line(&mut self, _text: &str) {}

    fn clock_millis(&mut self) -> f64 {
        0.0
    }

    fn observes_promise_lifecycle(&self) -> bool {
        true
    }

    fn create_promise_context(
        &mut self,
        _parent: Option<crate::HostExecutionContext>,
    ) -> Option<crate::HostExecutionContext> {
        let context = self.next.get() + 1;
        self.next.set(context);
        self.held.borrow_mut().insert(context, ());
        Some(crate::HostExecutionContext(context))
    }

    fn release_promise_contexts(&mut self, contexts: &[crate::HostExecutionContext]) {
        let mut held = self.held.borrow_mut();
        for context in contexts {
            assert!(
                held.remove(&context.0).is_some(),
                "context {} released once",
                context.0
            );
        }
    }
}

#[test]
fn collected_promises_release_their_host_contexts() {
    let host = PromiseContexts::default();
    let (created, held) = (host.next.clone(), host.held.clone());
    let mut runtime = Runtime::new(host);
    let program = Engine::compile(ExecutionRequest::script(
        "globalThis.kept = new Promise(() => {}); for (let i = 0; i < 1000; i++) new Promise(() => {});",
        "promise-contexts.js",
    ))
    .unwrap();
    runtime.execute(&program).unwrap();
    assert!(created.get() > 1000);
    runtime.collect(&program).unwrap();
    // Only the promise the global keeps holds its context.
    assert_eq!(held.borrow().len(), 1);
}
