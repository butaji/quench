//! The standard library as bytecode, from its sources: what a dev session runs once it adopted a
//! `qc/lib` edited on disk (`disk`), so the edit takes effect without rustc.
//!
//! The sources are one module, compiled by the QuenchCode compiler: a function of the primitives'
//! table and of a table the natives go in. Its `defprim` rows bind their primitives, and its
//! definitions and natives are its locals (the library's own names, out of Lua's globals); each
//! `defnative` also puts its native in the natives' table, which then registers them by qualified
//! name as the native library does.
//!
//! A native is a function Lua calls without a frame of its own: `(native-fn f)` makes the closure
//! `f` one, a native (`enter`) that calls it. Errors name and place a native's caller, so the
//! library's frames, which have no source, and the Rust frame that enters them are no levels
//! (`Vm::lua_frame`).

use crate::block::{Blocks, Ref};
use crate::qc::{boot, native, primitives};
use crate::value::Value;
use crate::vm::{Args, NativeFn, Vm};

/// The module's parameters: the primitives' table and the natives'.
const PRIMS: &str = "%prims";
const NATIVES: &str = "%natives";
/// The primitive that makes a closure a native, and the global table from each such native to
/// its closure.
const NATIVE_FN: &str = "native-fn";
const CLOSURES: &str = "lib%closures";

fn closures(vm: &mut Vm) -> Value {
    vm.get_global(CLOSURES)
}

/// A library native: calls its closure with its arguments, its results the closure's.
fn enter(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    // SAFETY: a native's function is in the slot below its arguments.
    let me = unsafe { *vm.slot(a.base - 1) };
    let (t, args) = (closures(vm), vm.args(a).to_vec());
    let f = vm.get(t, me);
    let r = vm.call(f, &args)?;
    Ok(vm.ret(a, &r))
}

/// `(native-fn f)`: a new native entering the closure `f`.
fn native_fn(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let f = vm.args(a).first().copied().unwrap_or(Value::NIL);
    let n = vm.heap.func_value(std::ptr::null(), Some(enter), 0);
    let t = closures(vm);
    vm.set(t, n, f)?;
    Ok(vm.ret(a, &[n]))
}

/// The library's own natives, for the image's imports.
pub const ENTRIES: &[(&str, NativeFn)] = &[("lib%enter", enter), (NATIVE_FN, native_fn)];

/// The module text of the library's `src`: its forms, bound as described above.
fn module(src: &str) -> Result<String, String> {
    let mut b = Blocks::default();
    let forms = crate::qc::reader::read_all(&mut b, src.as_bytes())?;
    let mut binds = vec![format!("({NATIVE_FN} (get {PRIMS} \"{NATIVE_FN}\"))")];
    let mut body = String::new();
    for &f in b.list(forms).unwrap_or_default() {
        match b.form(f) {
            Some(("defprim", [name, ..])) => {
                let name = text(&b, *name);
                binds.push(format!("({name} (get {PRIMS} \"{name}\"))"));
            }
            Some((head @ ("define" | "defnative"), [target, rest @ ..])) => {
                let name = definition(&b, *target, rest, &mut body)?;
                binds.push(format!("({name} nil)"));
                if head == "defnative" {
                    body.push_str(&format!("(put! {NATIVES} \"{name}\" ({NATIVE_FN} {name}))\n"));
                }
            }
            _ => body.push_str(&format!("{}\n", text(&b, f))),
        }
    }
    Ok(format!("(fn ({PRIMS} {NATIVES})\n(let ({})\n{body}nil))\n", binds.join(" ")))
}

/// `(define (name params...) body...)` or `(define name e)` as the assignment of the local
/// `name`, onto `out`: the name.
fn definition(b: &Blocks, target: Ref, rest: &[Ref], out: &mut String) -> Result<String, String> {
    let forms = rest.iter().map(|&r| text(b, r)).collect::<Vec<_>>().join(" ");
    let (name, value) = match b.list(target) {
        Some([name, params @ ..]) => {
            let params = params.iter().map(|&p| text(b, p)).collect::<Vec<_>>().join(" ");
            (text(b, *name), format!("(fn ({params}) {forms})"))
        }
        Some([]) => return Err("(define ()) needs a name".into()),
        None => (text(b, target), forms),
    };
    out.push_str(&format!("(set! {name} {value})\n"));
    Ok(name)
}

fn text(b: &Blocks, r: Ref) -> String {
    let mut out = String::new();
    b.write(r, 0, &mut out);
    out
}

/// Opens the library of the sources `src` on `vm`: compiles its module, calls it with the
/// primitives, and registers the natives it made.
pub fn open(vm: &mut Vm, src: &str) -> Result<(), String> {
    primitives::register(vm);
    // The module's compiler is the seed: its text is part of the image's key.
    let key = format!("{}{src}", crate::qc::disk::seed());
    let proto = boot::cached(vm, "stdlib", &key, |vm| {
        let qc = boot::compiler(vm)?;
        boot::compile(vm, qc, module(src)?.as_bytes(), "stdlib")
    })?;
    let f = boot::run(vm, proto)?.first().copied().ok_or("the library module has no value")?;
    let mark = vm.registry.len();
    vm.registry.push(f);
    let prims = crate::lib::table_of(vm, native::stdlib::PRIMS);
    vm.registry.push(prims);
    crate::lib::set_field_fn(vm, prims, NATIVE_FN, native_fn);
    let t = vm.table();
    vm.set_global(CLOSURES, t);
    let natives = vm.table();
    vm.registry.push(natives);
    let shown = |vm: &mut Vm, e| String::from_utf8_lossy(&vm.print_value(e)).into_owned();
    vm.call(f, &[prims, natives]).map_err(|e| shown(vm, e))?;
    let mut key = Value::NIL;
    while let Some((k, v)) = vm.next(natives, key).map_err(|e| shown(vm, e))? {
        let name = vm.str_bytes(k).map(|s| String::from_utf8_lossy(s).into_owned()).unwrap_or_default();
        crate::lib::register_value(vm, &name, v);
        key = k;
    }
    vm.registry.truncate(mark);
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::lua::load;
    use crate::vm::Vm;

    /// The library compiled from its sources counts varargs, computes and names its caller in
    /// errors as the native one does.
    #[test]
    fn the_library_from_its_sources_runs_as_the_native_one() {
        let mut vm = Vm::new();
        load::install(&mut vm).unwrap();
        super::open(&mut vm, crate::qc::native::STDLIB_TEXT).unwrap();
        let src = b"return select('#', 1, nil, 3), math.floor(2.5), select(2, pcall(function() return table.concat(nil) end))";
        let f = load::load(&mut vm, src, "t").unwrap();
        let r = vm.call(f, &[]).unwrap();
        let shown: Vec<String> = r.iter().map(|&v| String::from_utf8_lossy(&vm.print_value(v)).into_owned()).collect();
        assert_eq!(shown, ["3", "2", "t:1: bad argument #1 to 'concat' (table expected, got nil)"]);
    }
}
