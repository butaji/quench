//! Native API tests: value operations.

use super::*;

pub(super) const COMPARE: HostFunctionId = HostFunctionId(6);

pub(super) fn compare(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    context.collect()?;
    let result = context.equal_rooted(args[0], args[1]);
    context.collect()?;
    if let Err(error) = &result {
        context
            .host_as::<TestHost>()
            .state::<RefCell<State>>()
            .borrow_mut()
            .borrowed
            .extend(error.exception);
    }
    result.map(|equal| context.boolean(equal))
}

#[test]
fn native_value_operations_reject_foreign_and_released_roots() {
    let (mut runtime, _, _) = initialized("");
    let mut other = Runtime::new(state_host(Rc::default()));
    let foreign = other.root(Value::TRUE);
    let stale = runtime.root(Value::TRUE);
    assert!(runtime.release_root(stale));
    let valid = runtime.root(Value::TRUE);
    let mut context = NativeContext::new(&mut runtime.vm);
    for invalid in [foreign, stale] {
        for result in [
            context.truthy_rooted(invalid),
            context.same_value_rooted(invalid, valid),
            context.same_value_rooted(valid, invalid),
            context.equal_rooted(invalid, valid),
            context.equal_rooted(valid, invalid),
        ] {
            let error = result.unwrap_err();
            assert_eq!(error.to_string(), "released or foreign embedding root");
            assert!(error.exception.is_none());
        }
    }
}
