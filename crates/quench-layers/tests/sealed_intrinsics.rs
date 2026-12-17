//! Capture and restore must agree on the slot order even across deletions and collection.
extern crate quench_layers;

use quench_runtime::{Engine, ExecutionRequest, Host, NativeContext, RootedError, Runtime};

struct Bootstrap;

impl Host for Bootstrap {
    fn write_line(&mut self, _: &str) {}

    fn clock_millis(&mut self) -> f64 {
        0.0
    }

    fn initialize(cx: &mut NativeContext<'_>) -> Result<(), RootedError> {
        cx.evaluate_script_rooted(
            r#"
            globalThis.hole = {};
            Object.defineProperty(globalThis, 'trap', {
                configurable: true, get() { throw Error('unexpected read') }
            });
            globalThis.original = { prototype: { get [Symbol('key')]() { return 42 } } };
            globalThis.alias = original;
            delete globalThis.hole;
            "#,
            "bootstrap.js",
        )?;
        cx.seal_startup_intrinsics();
        cx.evaluate_script_rooted(
            r#"
            delete original.prototype[Reflect.ownKeys(original.prototype)[0]];
            delete globalThis.original;
            "#,
            "mutate.js",
        )?;
        cx.collect()?;
        cx.with_startup_intrinsics(|cx| {
            cx.evaluate_script_rooted(
                r#"
                if (original !== alias) throw Error('alias lost');
                const key = Reflect.ownKeys(original.prototype)[0];
                if (typeof key !== 'symbol' || original.prototype[key] !== 42)
                    throw Error('symbol or accessor lost');
                "#,
                "captured.js",
            )
        })?;
        Ok(())
    }
}

#[test]
fn sealed_slots_retain_prototype_edges_and_restore_guest_deletions() {
    let script = ExecutionRequest::script(
        r#"
        if ('original' in globalThis || Reflect.ownKeys(alias.prototype).length)
            throw Error('guest deletion lost');
        "#,
        "guest.js",
    );
    let program = Engine::compile(script).unwrap();
    Runtime::new(Bootstrap).execute(&program).unwrap();
}

struct PropertyRuns;

impl Host for PropertyRuns {
    fn write_line(&mut self, _: &str) {}

    fn clock_millis(&mut self) -> f64 {
        0.0
    }

    fn initialize(cx: &mut NativeContext<'_>) -> Result<(), RootedError> {
        cx.evaluate_script_rooted(
            r#"
            globalThis.small = { first: 1, second: 2 };
            globalThis.large = {};
            for (let i = 0; i < 160; i++) large['k' + i] = i;
            large.k78 = undefined;
            delete large.k79;
            "#,
            "properties.js",
        )?;
        cx.seal_startup_intrinsics();
        cx.evaluate_script_rooted(
            "small.second = 7; large.k80 = small; large.k159 = 1.25;",
            "replace.js",
        )?;
        cx.collect()?;
        cx.with_startup_intrinsics(|cx| {
            cx.evaluate_script_rooted(
                r#"
                if (small.second !== 2 || large.k80 !== 80 || large.k159 !== 159 ||
                    !('k78' in large) || large.k78 !== undefined || 'k79' in large)
                    throw Error('incorrect captured values');
                "#,
                "check-originals.js",
            )
        })?;
        Ok(())
    }
}

#[test]
fn sealed_slots_detect_value_changes_across_inline_and_arena_storage() {
    let script = ExecutionRequest::script(
        r#"
        const copy = {...large};
        if (small.second !== 7 || copy.k80 !== small || copy.k159 !== 1.25 ||
            !('k78' in copy) || 'k79' in copy || Object.values(copy).length !== 159)
            throw Error('incorrect restored values');
        "#,
        "check-replacements.js",
    );
    Runtime::new(PropertyRuns)
        .execute(&Engine::compile(script).unwrap())
        .unwrap();
}
