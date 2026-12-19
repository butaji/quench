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
use crate::qc::builder::MAX_REGS;
use crate::qc::{boot, disk, native, primitives};
use crate::value::Value;
use crate::vm::{Args, NativeFn, Vm};

/// The module's parameters: the primitives' table and the natives'.
const PRIMS: &str = "%prims";
const NATIVES: &str = "%natives";
/// The primitive that makes a closure a native, and the global table from each such native to
/// its closure.
const NATIVE_FN: &str = "native-fn";
const CLOSURES: &str = "lib%closures";
/// The module's third parameter: the exports of the earlier files it imports, by position.
const IMPORTS: &str = "%imports";
/// The module's parameters, which are its locals' registers too.
const PARAMS: usize = 3;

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

/// A definition exported by a file: its name, the file's index and its position in the file's
/// exports.
type Export = (String, usize, usize);

/// A file compiled as a module: its text, the names it defines in order, and the imports its text
/// mentions.
struct Module {
    text: String,
    names: Vec<String>,
    imports: Vec<Export>,
}

/// The name a top-level `defprim`, `define` or `defnative` form defines.
fn defined(b: &Blocks, form: Ref) -> Option<String> {
    match b.form(form) {
        Some(("defprim", [name, ..])) => Some(text(b, *name)),
        Some(("define" | "defnative", [target, ..])) => Some(match b.list(*target) {
            Some([name, ..]) => text(b, *name),
            _ => text(b, *target),
        }),
        _ => None,
    }
}

/// The earlier exports that source `src` mentions and does not define (`own`), each once, in
/// order of first mention.
fn imports_of(src: &str, own: &[String], exports: &[Export]) -> Vec<Export> {
    let mut out: Vec<Export> = Vec::new();
    for tok in src.split(|c: char| c.is_whitespace() || "()[]\"';`".contains(c)) {
        if own.iter().any(|n| n == tok) || out.iter().any(|e| e.0 == tok) {
            continue;
        }
        if let Some(e) = exports.iter().rev().find(|e| e.0 == tok) {
            out.push(e.clone());
        }
    }
    out
}

/// The module text of the library's file `src`: its forms, bound as described above. Its imports
/// are bound from the module's third parameter, and it returns the list of its names.
fn module(src: &str, exports: &[Export]) -> Result<Module, String> {
    let mut b = Blocks::default();
    let forms = crate::qc::reader::read_all(&mut b, src.as_bytes())?;
    let items = b.list(forms).unwrap_or_default().to_vec();
    let names: Vec<String> = items.iter().filter_map(|&f| defined(&b, f)).collect();
    let imports = imports_of(src, &names, exports);
    let mut binds = vec![format!("({NATIVE_FN} (get {PRIMS} \"{NATIVE_FN}\"))")];
    binds.extend(imports.iter().enumerate().map(|(j, e)| format!("({} (get {IMPORTS} {}))", e.0, j + 1)));
    let mut body = String::new();
    for &f in &items {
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
    if binds.len() + PARAMS > MAX_REGS {
        return Err(format!("defines {} names, over {MAX_REGS} registers", binds.len() + PARAMS));
    }
    let exported = names.join(" ");
    let text = format!("(fn ({PRIMS} {NATIVES} {IMPORTS})\n(let ({})\n{body}(list {exported})))\n", binds.join(" "));
    Ok(Module { text, names, imports })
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

/// The files of the library loaded so far: the primitives' and the natives' tables, the exports
/// of each file (rooted in the VM's registry through `tables`).
struct Loader {
    prims: Value,
    natives: Value,
    exports: Vec<Export>,
    tables: Vec<Value>,
}

impl Loader {
    /// Compiles file `path` (text `src`) as a module, runs it with its imports and records its
    /// exports.
    fn file(&mut self, vm: &mut Vm, path: &str, src: &str) -> Result<(), String> {
        let m = module(src, &self.exports).map_err(|e| format!("{path}: {e}"))?;
        let proto = boot::cached(vm, "stdlib", &format!("{}{}", disk::seed(), m.text), |vm| {
            let qc = boot::compiler(vm)?;
            boot::compile(vm, qc, m.text.as_bytes(), "stdlib")
        })
        .map_err(|e| format!("{path}: {e}"))?;
        let f = boot::run(vm, proto)?.first().copied().ok_or("the library module has no value")?;
        vm.registry.push(f);
        let imports = vm.table();
        vm.registry.push(imports);
        for (j, e) in m.imports.iter().enumerate() {
            let slot = vm.int(e.2 as i64 + 1);
            let v = vm.get(self.tables[e.1], slot);
            let k = vm.int(j as i64 + 1);
            vm.set(imports, k, v).map_err(|e| format!("{path}: {}", show(vm, e)))?;
        }
        let r = vm.call(f, &[self.prims, self.natives, imports]).map_err(|e| format!("{path}: {}", show(vm, e)))?;
        let t = r.first().copied().ok_or("the library module returns no exports")?;
        vm.registry.push(t);
        self.tables.push(t);
        let file = self.tables.len() - 1;
        self.exports.extend(m.names.into_iter().enumerate().map(|(i, n)| (n, file, i)));
        Ok(())
    }
}

fn show(vm: &mut Vm, e: Value) -> String {
    String::from_utf8_lossy(&vm.print_value(e)).into_owned()
}

/// Opens the library of `files` (each a path and its text, in load order) on `vm`: each file is
/// compiled as a module, run with the primitives, the natives' table and the exports it imports,
/// and the natives the modules made are registered.
pub fn open(vm: &mut Vm, files: &[(&str, &str)]) -> Result<(), String> {
    primitives::register(vm);
    let mark = vm.registry.len();
    let prims = crate::lib::table_of(vm, native::stdlib::PRIMS);
    vm.registry.push(prims);
    crate::lib::set_field_fn(vm, prims, NATIVE_FN, native_fn);
    let closures = vm.table();
    vm.set_global(CLOSURES, closures);
    let natives = vm.table();
    vm.registry.push(natives);
    let mut loader = Loader { prims, natives, exports: Vec::new(), tables: Vec::new() };
    for &(path, src) in files {
        loader.file(vm, path, src)?;
    }
    let mut key = Value::NIL;
    while let Some((k, v)) = vm.next(natives, key).map_err(|e| show(vm, e))? {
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
        super::open(&mut vm, crate::qc::native::STDLIB_FILES).unwrap();
        let src = b"return select('#', 1, nil, 3), math.floor(2.5), select(2, pcall(function() return table.concat(nil) end))";
        let f = load::load(&mut vm, src, "t").unwrap();
        let r = vm.call(f, &[]).unwrap();
        let shown: Vec<String> = r.iter().map(|&v| String::from_utf8_lossy(&vm.print_value(v)).into_owned()).collect();
        assert_eq!(shown, ["3", "2", "t:1: bad argument #1 to 'concat' (table expected, got nil)"]);
    }
}
