//! Promises: `napi_create_promise` hands out a deferred whose resolving functions the addon
//! settles once, through the `napiPromiseExecutor` host function that records them.

use super::abi::node_api;
use super::{api, js_api, out, Context, Env, NapiValue, Status, Thrown};
use crate::host::shared_vm::operation;
use quench_runtime::{RootId, RootedError};

/// A promise's resolving functions, retained until one settles it.
pub(crate) struct Deferred {
    resolve: RootId,
    reject: RootId,
}

/// The resolving functions `napi_create_promise`'s executor receives: resolve, then reject.
const RESOLVING_FUNCTIONS: usize = 2;

/// The executor of `napi_create_promise`: records the resolving functions in its data.
pub(crate) fn promise_executor(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let slots = c.host_function_data()?;
    for (index, &function) in args.iter().take(RESOLVING_FUNCTIONS).enumerate() {
        let key = c.number(index as f64);
        c.set_property_rooted(slots, key, function, slots)?;
    }
    Ok(c.undefined())
}

fn settle(env: *mut Env, deferred: *mut Deferred, value: NapiValue, resolve: bool) -> Status {
    js_api(env, |env, c| {
        if deferred.is_null() {
            return Err(Status::InvalidArg);
        }
        let value = env.value(value)?;
        // SAFETY: a deferred is settled once, which ends its lifetime.
        let deferred = unsafe { Box::from_raw(deferred) };
        let function = if resolve {
            deferred.resolve
        } else {
            deferred.reject
        };
        let undefined = c.undefined();
        let result = c.call_rooted(function, undefined, &[value]);
        c.release_root(deferred.resolve);
        c.release_root(deferred.reject);
        result.napi(env, c).map(drop)
    })
}

node_api! {
    fn napi_create_promise(env: *mut Env, deferred: *mut *mut Deferred, promise: *mut NapiValue) -> Status {
        js_api(env, |env, c| {
            if deferred.is_null() || promise.is_null() {
                return Err(Status::InvalidArg);
            }
            let constructor = super::objects::intrinsic(env, c, &["Promise"])?;
            let slots = c.array_rooted(&[]).napi(env, c)?;
            let operation = operation!("napiPromiseExecutor");
            let executor = c.host_function_with_data(operation, slots).napi(env, c)?;
            let created = c.construct_rooted(constructor, constructor, &[executor]).napi(env, c)?;
            let mut functions = [None, None];
            for (index, slot) in functions.iter_mut().enumerate() {
                let key = c.number(index as f64);
                let function = c.get_property_rooted(slots, key).napi(env, c)?;
                *slot = Some(c.retain(function).napi(env, c)?);
            }
            let [Some(resolve), Some(reject)] = functions else { return Err(Status::GenericFailure) };
            out(deferred, Box::into_raw(Box::new(Deferred { resolve, reject })))?;
            out(promise, env.handle(created))
        })
    }

    fn napi_resolve_deferred(env: *mut Env, deferred: *mut Deferred, value: NapiValue) -> Status {
        settle(env, deferred, value, true)
    }

    fn napi_reject_deferred(env: *mut Env, deferred: *mut Deferred, value: NapiValue) -> Status {
        settle(env, deferred, value, false)
    }

    fn napi_is_promise(env: *mut Env, value: NapiValue, result: *mut bool) -> Status {
        api(env, |env, c| {
            let value = env.value(value)?;
            out(result, c.is_promise_rooted(value).napi(env, c)?)
        })
    }
}
