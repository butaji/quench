//! The tooling lane behind the `qx` binary: QuenchCode and Lua loaded from disk at run time, so an
//! edit to a `.qc` or `.lua` file needs no rustc. Everything here calls the library's own entry
//! points (`qc::boot`, `lua::load`, `qc::disasm`); it adds no second compiler or loader.

pub mod build;
pub mod codegen;
pub mod cost;
pub mod diff;
pub mod generate;
pub mod js;
pub mod laws;
#[cfg(feature = "lint")]
pub mod lint;
pub mod opcost;
pub mod perf;
pub mod prim;
pub mod prof;
pub mod quench;
pub mod repl;
pub mod rss;
pub mod run;
pub mod session;
pub mod test262;
pub mod valgrind;
pub mod watch;

use ql::proto::Proto;
use ql::value::Value;
use ql::{Args, NativeFn, Vm};

/// Trusted raw-Value adapter for developer tools. These wrappers are private to the `qx` binary;
/// library users must call the corresponding unsafe `*_unchecked` API directly.
pub(super) trait TrustedVmRaw {
    fn load(&mut self, p: Box<Proto>) -> Value;
    fn call(&mut self, f: Value, args: &[Value]) -> Result<Vec<Value>, Value>;
    fn print_value(&mut self, v: Value) -> Vec<u8>;
    fn arg(&self, a: Args, i: usize) -> Value;
    fn ret(&mut self, a: Args, vals: &[Value]) -> usize;
    fn str_bytes(&self, v: Value) -> Option<&[u8]>;
    fn register_native(&mut self, name: &str, f: NativeFn);
    fn root_forever(&mut self, v: Value);
    fn with_roots<R>(&mut self, vals: &[Value], f: impl FnOnce(&mut Vm) -> R) -> R;
}

impl TrustedVmRaw for Vm {
    fn load(&mut self, p: Box<Proto>) -> Value {
        // SAFETY: tool loaders build prototypes from this VM's own values.
        unsafe { self.load_unchecked(p) }
    }
    fn call(&mut self, f: Value, args: &[Value]) -> Result<Vec<Value>, Value> {
        // SAFETY: tool callers pass live values owned by this VM and obey its rooting rules.
        unsafe { self.call_unchecked(f, args) }
    }
    fn print_value(&mut self, v: Value) -> Vec<u8> {
        // SAFETY: tool callers format values returned by this VM.
        unsafe { self.print_value_unchecked(v) }
    }
    fn arg(&self, a: Args, i: usize) -> Value {
        // SAFETY: native callbacks receive the active stack window from this VM.
        unsafe { self.arg_unchecked(a, i) }
    }
    fn ret(&mut self, a: Args, vals: &[Value]) -> usize {
        // SAFETY: native callbacks return values built by this VM into their active stack window.
        unsafe { self.ret_unchecked(a, vals) }
    }
    fn str_bytes(&self, v: Value) -> Option<&[u8]> {
        // SAFETY: tool callers use strings returned by this VM.
        unsafe { self.str_bytes_unchecked(v) }
    }
    fn register_native(&mut self, name: &str, f: NativeFn) {
        // SAFETY: tool callbacks only produce values for the VM that invokes them.
        unsafe { self.register_native_unchecked(name, f) }
    }
    fn root_forever(&mut self, v: Value) {
        // SAFETY: tool setup pins Values created by this VM.
        unsafe { self.root_forever_unchecked(v) }
    }
    fn with_roots<R>(&mut self, vals: &[Value], f: impl FnOnce(&mut Vm) -> R) -> R {
        // SAFETY: tool scopes hold live Values from this VM and root new values before collection.
        unsafe { self.with_roots_unchecked(vals, f) }
    }
}

pub(super) fn shown(vm: &mut Vm, v: Value) -> String {
    // SAFETY: tool callers pass live values from `vm`.
    unsafe { ql::qc::mix::shown_unchecked(vm, v) }
}

pub(super) fn call(vm: &mut Vm, name: &str, args: &[Value]) -> Result<Value, String> {
    // SAFETY: tool callers pass live argument Values from `vm`.
    unsafe { ql::qc::mix::call_unchecked(vm, name, args) }
}
