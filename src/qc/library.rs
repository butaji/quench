//! The standard library as bytecode, from its sources: what a dev session runs once it adopted a
//! `qc/lib` edited on disk (`disk`), so the edit takes effect without rustc.
//!
//! The sources are one module, compiled by the QuenchCode compiler: a function of one input vector
//! (the primitives' table, then the exports of the files it imports) returning the exports of its
//! definitions, then the natives it defines. Its `defprim` rows bind their primitives, and its
//! definitions are a `letrec*` (the library's own names, out of Lua's globals); the natives are
//! registered by qualified name as the native library does.
//!
//! A native is a function Lua calls without a frame of its own: `(native-fn f)` makes the closure
//! `f` one, a native (`enter`) that calls it. Errors name and place a native's caller, so the
//! library's frames, which have no source, and the Rust frame that enters them are no levels
//! (`Vm::lua_frame`).

use crate::block::{Blocks, Ref};
use crate::qc::builder::MAX_REGS;
use crate::proto::Proto;
use crate::qc::par::compile::compile_all;
use crate::qc::{boot, native, primitives};
use crate::value::Value;
use crate::vm::{Args, NativeFn, Roots, Vm};

/// The module's parameter: the input vector. Its slot `PRIMS_SLOT` is the primitives' table, and
/// its slots from `FIRST_IMPORT_SLOT` the exports of the earlier files it imports, by position.
const INPUT: &str = "%in";
const PRIMS: &str = "%prims";
const PRIMS_SLOT: usize = 1;
const FIRST_IMPORT_SLOT: usize = 2;
/// The primitive that makes a closure a native, and the global table from each such native to
/// its closure.
const NATIVE_FN: &str = "native-fn";
const CLOSURES: &str = "lib%closures";
/// The module's parameter, which is a local's register too.
const PARAMS: usize = 1;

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

/// A file compiled as a module: its text, the names it exports in order (its natives among them),
/// which of those are natives, and the imports its text mentions.
struct Module {
    text: String,
    names: Vec<String>,
    natives: Vec<String>,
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

/// The module text of the library's file `src`: a function of its input vector whose `letrec*`
/// binds, in order, its primitives, its imports, its definitions and its other top-level forms
/// (each as a binding for its effect), and which returns its exports and then its natives' closures
/// made native.
fn module(src: &str, exports: &[Export]) -> Result<Module, String> {
    let mut b = Blocks::default();
    let forms = crate::qc::reader::read_all(&mut b, src.as_bytes())?;
    let items = b.list(forms).unwrap_or_default().to_vec();
    let names: Vec<String> = items.iter().filter_map(|&f| defined(&b, f)).collect();
    let natives: Vec<String> = items.iter().filter(|&&f| matches!(b.form(f), Some(("defnative", _)))).filter_map(|&f| defined(&b, f)).collect();
    let imports = imports_of(src, &names, exports);
    let mut binds = vec![format!("({PRIMS} (get {INPUT} {PRIMS_SLOT}))"), format!("({NATIVE_FN} (get {PRIMS} \"{NATIVE_FN}\"))")];
    binds.extend(imports.iter().enumerate().map(|(j, e)| format!("({} (get {INPUT} {}))", e.0, j + FIRST_IMPORT_SLOT)));
    for (k, &f) in items.iter().enumerate() {
        match b.form(f) {
            Some(("defprim", [name, ..])) => {
                let name = text(&b, *name);
                binds.push(format!("({name} (get {PRIMS} \"{name}\"))"));
            }
            Some(("define" | "defnative", [target, rest @ ..])) => binds.push(definition(&b, *target, rest)?),
            _ => binds.push(format!("(%effect{k} {})", text(&b, f))),
        }
    }
    if binds.len() + PARAMS > MAX_REGS {
        return Err(format!("defines {} names, over {MAX_REGS} registers", binds.len() + PARAMS));
    }
    let closures: Vec<String> = natives.iter().map(|n| format!("({NATIVE_FN} {n})")).collect();
    let results = names.iter().cloned().chain(closures).collect::<Vec<_>>().join(" ");
    let text = format!("(fn ({INPUT})\n(letrec* ({})\n(list {results})))\n", binds.join("\n"));
    Ok(Module { text, names, natives, imports })
}

/// `(define (name params...) body...)` or `(define name e)` as its binding `(name value)`.
fn definition(b: &Blocks, target: Ref, rest: &[Ref]) -> Result<String, String> {
    let forms = rest.iter().map(|&r| text(b, r)).collect::<Vec<_>>().join(" ");
    Ok(match b.list(target) {
        Some([name, params @ ..]) => {
            let params = params.iter().map(|&p| text(b, p)).collect::<Vec<_>>().join(" ");
            format!("({} (fn ({params}) {forms}))", text(b, *name))
        }
        Some([]) => return Err("(define ()) needs a name".into()),
        None => format!("({} {forms})", text(b, target)),
    })
}

fn text(b: &Blocks, r: Ref) -> String {
    let mut out = String::new();
    b.write(r, 0, &mut out);
    out
}

/// The files of the library loaded so far: the primitives' table, the exports table of each file
/// (rooted in the scope `open` runs in) and the natives to register, each by its export.
struct Loader {
    prims: Value,
    tables: Vec<Value>,
    natives: Vec<Export>,
}

impl Loader {
    /// Runs file `path`'s module `m` (compiled to `proto`) on its input vector (the primitives
    /// and the imports) and records its exports and natives.
    fn file(&mut self, vm: &mut Vm, roots: &mut Roots, path: &str, m: Module, proto: Proto) -> Result<(), String> {
        let f = boot::run(vm, proto)?.first().copied().ok_or("the library module has no value")?;
        let f = roots.push(vm, f);
        let input = self.input(vm, roots, path, &m.imports)?;
        let out = vm.call(f, &[input]).map_err(|e| format!("{path}: {}", show(vm, e)))?;
        let t = out.first().copied().ok_or("the library module returns no exports")?;
        let t = roots.push(vm, t);
        self.tables.push(t);
        let file = self.tables.len() - 1;
        let base = m.names.len();
        self.natives.extend(m.natives.into_iter().enumerate().map(|(i, n)| (n, file, base + i)));
        Ok(())
    }

    /// The module's input vector: the primitives, then the imports' exports by position.
    fn input(&self, vm: &mut Vm, roots: &mut Roots, path: &str, imports: &[Export]) -> Result<Value, String> {
        let input = vm.table();
        let input = roots.push(vm, input);
        let k = vm.int(PRIMS_SLOT as i64);
        vm.set(input, k, self.prims).map_err(|e| format!("{path}: {}", show(vm, e)))?;
        for (j, e) in imports.iter().enumerate() {
            let from = vm.int(e.2 as i64 + 1);
            let v = vm.get(self.tables[e.1], from);
            let k = vm.int((j + FIRST_IMPORT_SLOT) as i64);
            vm.set(input, k, v).map_err(|e| format!("{path}: {}", show(vm, e)))?;
        }
        Ok(input)
    }
}

fn show(vm: &mut Vm, e: Value) -> String {
    String::from_utf8_lossy(&vm.print_value(e)).into_owned()
}

/// The module of each of `files`, in load order: each imports the exports of the files before it.
fn modules<'a>(files: &[(&'a str, &str)]) -> Result<Vec<(&'a str, Module)>, String> {
    let mut exports: Vec<Export> = Vec::new();
    let mut out = Vec::with_capacity(files.len());
    for (file, &(path, src)) in files.iter().enumerate() {
        let m = module(src, &exports).map_err(|e| format!("{path}: {e}"))?;
        exports.extend(m.names.iter().enumerate().map(|(i, n)| (n.clone(), file, i)));
        out.push((path, m));
    }
    Ok(out)
}

/// The kind of the library modules' images, and their chunks' name.
const IMAGES: &str = "stdlib";

/// Opens the library of `files` (each a path and its text, in load order) on `vm`: each file is
/// compiled as a module, run on the primitives and the exports it imports, and its natives are
/// registered.
pub fn open(vm: &mut Vm, files: &[(&str, &str)]) -> Result<(), String> {
    primitives::register(vm);
    let modules = modules(files)?;
    let texts: Vec<String> = modules.iter().map(|(_, m)| m.text.clone()).collect();
    let compiled = compile_all(vm, IMAGES, IMAGES, &texts).into_iter().zip(&modules).map(|(p, (path, _))| p.map_err(|e| format!("{path}: {e}")));
    let compiled = compiled.collect::<Result<Vec<Proto>, String>>()?;
    vm.rooted(|vm, roots| {
        let prims = crate::lib::table_of(vm, native::stdlib::PRIMS);
        let prims = roots.push(vm, prims);
        crate::lib::set_field_fn(vm, prims, NATIVE_FN, native_fn);
        let closures = vm.table();
        vm.set_global(CLOSURES, closures);
        let mut loader = Loader { prims, tables: Vec::new(), natives: Vec::new() };
        for ((path, m), proto) in modules.into_iter().zip(compiled) {
            loader.file(vm, roots, path, m, proto)?;
        }
        for (name, file, pos) in loader.natives {
            let slot = vm.int(pos as i64 + 1);
            let v = vm.get(loader.tables[file], slot);
            crate::lib::register_value(vm, &name, v);
        }
        Ok(())
    })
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
