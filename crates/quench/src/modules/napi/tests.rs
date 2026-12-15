use super::*;
use quench_runtime::{Engine, Host, Runtime};

fn test_env(root: RootId) -> *mut Env {
    Box::into_raw(Box::new(Env {
        handles: RefCell::new(Vec::new()),
        pending_exception: Cell::new(None),
        last_error: RefCell::new(ExtendedErrorInfo::default()),
        module_api_version: 0,
        file_url: CString::default(),
        wraps: root,
        type_tags: root,
        template_instances: root,
        weak_map_set: root,
        weak_map_delete: root,
        instance_data: Cell::new(None),
        cleanup_hooks: Default::default(),
        open_callback_scopes: Cell::new(0),
        external_memory: Cell::new(0),
        finalizers: RefCell::new(Vec::new()),
        events: work::new_events().unwrap(),
        pending_async_work: Cell::new(0),
        threadsafe_functions: RefCell::new(Vec::new()),
    }))
}

fn verify_guards(c: &mut Context<'_>) {
    let root = c.undefined();
    let env = test_env(root);
    assert!(with_current(|_| ()).is_none());
    let outer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = enter(c, env, |env| {
            // SAFETY: `env` was allocated above for this scope.
            unsafe { &*env }.handle(root);
            assert_eq!(
                with_current(|_| CURRENT.with(Cell::get).is_null()),
                Some(true)
            );
            assert!(!CURRENT.with(Cell::get).is_null());
            let inner = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                with_current(|_| panic!("inner"));
            }));
            assert!(inner.is_err() && !CURRENT.with(Cell::get).is_null());
            panic!("outer");
        });
    }));
    assert!(outer.is_err() && CURRENT.with(Cell::get).is_null());
    // SAFETY: `env` is still exclusively owned here; release it after checking handles.
    assert!(unsafe { &*env }.handles.borrow().is_empty());
    unsafe { drop(Box::from_raw(env)) };
}

struct TestHost;

impl Host for TestHost {
    fn profile(&self) -> quench_runtime::HostProfile {
        quench_runtime::HostProfile {
            runs_lane: false,
            ..quench_runtime::HostProfile::standard()
        }
    }
    fn write_line(&mut self, _: &str) {}
    fn clock_millis(&mut self) -> f64 {
        0.0
    }
    fn initialize(c: &mut Context<'_>) -> Result<(), RootedError> {
        verify_guards(c);
        RAN.with(|ran| ran.set(true));
        Ok(())
    }
}

thread_local! {
    static RAN: Cell<bool> = const { Cell::new(false) };
}

#[test]
fn current_and_enter_restore_tls_and_handles_on_unwind() {
    RAN.with(|ran| ran.set(false));
    let program = Engine::specialize("0;", "napi-guard-test.js").unwrap();
    Runtime::new(TestHost).execute(&program).unwrap();
    assert!(RAN.with(Cell::get));
}
