//! Shared WAST execution protocol and directive scoring.

use std::borrow::Cow;

use quench_runtime::WasmValue;
use wasmparser::WasmFeatures;
use wast::{WastExecute, WastInvoke, WastRet, Wat};

use crate::shared_wast::Store;
use crate::wast_script::{DirectiveKind, DirectiveResult};

pub(crate) enum Outcome<V> {
    Values(Vec<V>),
    Trap(Cow<'static, str>),
    Exception,
    Unimplemented(String),
    Missing,
}

pub(crate) enum LinkError {
    Exception,
    Unlinkable(String),
    Trap(String),
    Unsupported(String),
}

pub(crate) fn score_return(
    line: usize,
    exec: &mut WastExecute<'_>,
    expected: &[WastRet<'_>],
    store: &mut Store,
    features: WasmFeatures,
) -> DirectiveResult {
    let kind = DirectiveKind::AssertReturn;
    match store.run(exec, features) {
        Outcome::Unimplemented(got) => DirectiveResult::unimplemented(line, kind, got),
        Outcome::Values(got) => compare_rets(line, kind, expected, &got, store),
        Outcome::Trap(got) => DirectiveResult::fail(line, kind, "return", got.to_string()),
        Outcome::Exception => DirectiveResult::fail(line, kind, "return", "exception"),
        Outcome::Missing => DirectiveResult::fail(line, kind, "return", "unknown export"),
    }
}

pub(crate) fn score_trap(
    line: usize,
    exec: &mut WastExecute<'_>,
    message: &str,
    store: &mut Store,
    features: WasmFeatures,
) -> DirectiveResult {
    let kind = DirectiveKind::AssertTrap;
    let expected = format!("trap ({message})");
    match store.run(exec, features) {
        Outcome::Unimplemented(got) => DirectiveResult::unimplemented(line, kind, got),
        Outcome::Trap(got) if trap_matches(&got, message) => {
            DirectiveResult::pass(line, kind, expected, got.to_string())
        }
        Outcome::Trap(got) => DirectiveResult::fail(line, kind, expected, got.to_string()),
        Outcome::Values(_) => DirectiveResult::fail(line, kind, expected, "return"),
        Outcome::Exception => DirectiveResult::fail(line, kind, expected, "exception"),
        Outcome::Missing => DirectiveResult::fail(line, kind, expected, "unknown export"),
    }
}

pub(crate) fn score_exception(
    line: usize,
    exec: &mut WastExecute<'_>,
    store: &mut Store,
    features: WasmFeatures,
) -> DirectiveResult {
    let kind = DirectiveKind::AssertException;
    match store.run(exec, features) {
        Outcome::Exception => DirectiveResult::pass(line, kind, "exception", "exception"),
        Outcome::Unimplemented(got) => DirectiveResult::unimplemented(line, kind, got),
        Outcome::Trap(got) => DirectiveResult::fail(line, kind, "exception", got.to_string()),
        Outcome::Values(_) => DirectiveResult::fail(line, kind, "exception", "return"),
        Outcome::Missing => DirectiveResult::fail(line, kind, "exception", "unknown export"),
    }
}

pub(crate) fn score_unlinkable(
    line: usize,
    module: &mut Wat<'_>,
    message: &str,
    features: WasmFeatures,
    store: &mut Store,
) -> DirectiveResult {
    let kind = DirectiveKind::AssertUnlinkable;
    let expected = format!("unlinkable ({message})");
    let bytes = match module.encode() {
        Ok(bytes) => bytes,
        Err(error) => return DirectiveResult::fail(line, kind, expected, error.to_string()),
    };
    match store.try_link(&bytes, features) {
        Err(LinkError::Unlinkable(got)) => DirectiveResult::pass(line, kind, expected, got),
        Err(LinkError::Unsupported(got)) => DirectiveResult::fail(line, kind, expected, got),
        Err(LinkError::Trap(got)) => DirectiveResult::fail(line, kind, expected, got),
        Err(LinkError::Exception) => DirectiveResult::fail(line, kind, expected, "exception"),
        Ok(()) => DirectiveResult::fail(line, kind, expected, "linked"),
    }
}

pub(crate) fn score_exhaustion(
    line: usize,
    invoke: &WastInvoke<'_>,
    message: &str,
    store: &mut Store,
) -> DirectiveResult {
    let kind = DirectiveKind::AssertExhaustion;
    let expected = format!("exhaustion ({message})");
    match store.invoke(invoke) {
        Outcome::Unimplemented(got) => DirectiveResult::unimplemented(line, kind, got),
        Outcome::Trap(got) if trap_matches(&got, message) || got.contains("exhaust") => {
            DirectiveResult::pass(line, kind, expected, got.to_string())
        }
        Outcome::Trap(got) => DirectiveResult::fail(line, kind, expected, got.to_string()),
        Outcome::Values(_) => DirectiveResult::fail(line, kind, expected, "return"),
        Outcome::Exception => DirectiveResult::fail(line, kind, expected, "exception"),
        Outcome::Missing => DirectiveResult::fail(line, kind, expected, "unknown export"),
    }
}

pub(crate) fn score_invoke(
    line: usize,
    invoke: &WastInvoke<'_>,
    store: &mut Store,
) -> DirectiveResult {
    let kind = DirectiveKind::Invoke;
    match store.invoke(invoke) {
        Outcome::Unimplemented(got) => DirectiveResult::unimplemented(line, kind, got),
        Outcome::Values(_) => DirectiveResult::pass(line, kind, "invoke", "ok"),
        Outcome::Trap(got) => DirectiveResult::fail(line, kind, "invoke", got.to_string()),
        Outcome::Exception => DirectiveResult::fail(line, kind, "invoke", "exception"),
        Outcome::Missing => DirectiveResult::fail(line, kind, "invoke", "unknown export"),
    }
}

fn compare_rets(
    line: usize,
    kind: DirectiveKind,
    expected: &[WastRet<'_>],
    got: &[WasmValue],
    store: &Store,
) -> DirectiveResult {
    if expected.len() != got.len() {
        return DirectiveResult::fail(
            line,
            kind,
            format!("{} values", expected.len()),
            format!("{} values", got.len()),
        );
    }
    for (want, got) in expected.iter().zip(got) {
        if !matches!(want, WastRet::Core(want) if store.matches_result(got, want)) {
            return DirectiveResult::fail(line, kind, format!("{want:?}"), format!("{got:?}"));
        }
    }
    DirectiveResult::pass(line, kind, "match", "match")
}

fn trap_matches(got: &str, expected: &str) -> bool {
    got.contains(expected) || expected.contains(got)
}
