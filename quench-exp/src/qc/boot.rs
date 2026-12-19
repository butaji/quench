//! The QuenchCode compiler: the generating extension cogen makes of qc-interp (the seed,
//! qc/gen/qc-compiler.qc, loaded as bytecode) takes source to a residual Block program, and the
//! Block compiler (`compile`) takes that to prototypes. Running a chunk, and taking its prototype.

use crate::proto::Proto;
use crate::qc::compile::compile_chunk;
use crate::qc::reader::read_all;
use crate::qc::vm_heap::source_data;
use crate::tree::Tree;
use crate::value::Value;
use crate::vm::Vm;

fn error(vm: &mut Vm, e: Value) -> String {
    String::from_utf8_lossy(&vm.print_value(e)).into_owned()
}

/// Runs a chunk: its results.
pub fn run(vm: &mut Vm, p: Proto) -> Result<Vec<Value>, String> {
    let f = vm.load(Box::new(p));
    vm.call(f, &[]).map_err(|e| error(vm, e))
}

/// The generated QuenchCode compiler, qc/gen/qc-compiler.qc.
pub const SEED: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/qc/gen/qc-compiler.qc"));

/// The QuenchCode compiler (the seed, compiled to bytecode by the Block compiler when QuenchCode
/// first needs compiling) installed on `vm`: its generating function, rooted.
pub fn compiler(vm: &mut Vm) -> Result<Value, String> {
    compiler_of(vm, SEED)
}

/// The QuenchCode compiler from the seed text `seed` (a session reads it from disk, so a
/// regenerated seed takes effect without a rebuild).
pub fn compiler_of(vm: &mut Vm, seed: &str) -> Result<Value, String> {
    let proto = compile_chunk(vm, &read_all(seed.as_bytes())?, "qc-compiler")?;
    let f = run(vm, proto)?.first().copied().ok_or("qc: the seed has no entry")?;
    vm.registry.push(f);
    Ok(f)
}

/// The residual of program data `program` by the compiler `qc` (see `compiler`), as the chunk of
/// its entry: the other residual definitions, then the entry's body.
fn chunk(vm: &mut Vm, qc: Value, program: Value) -> Result<Vec<Tree>, String> {
    let svals = vm.table();
    vm.set(svals, Value::int(1), program).map_err(|e| error(vm, e))?;
    let prefix = vm.string(b"qc%");
    let r = vm.call(qc, &[svals, prefix]).map_err(|e| error(vm, e))?;
    let Some(Tree::List(mut forms)) = r.first().map(|&r| tree(vm, r)) else { return Err("qc: no residual program".into()) };
    let entry = forms.pop();
    let body = forms.iter().position(|f| matches!(f, Tree::List(d) if matches!(d.get(1), Some(Tree::List(t)) if t.first() == entry.as_ref())));
    let Some(Tree::List(def)) = body.map(|i| forms.remove(i)) else { return Err("qc: no residual entry".into()) };
    forms.extend(def.into_iter().skip(2));
    Ok(forms)
}

/// Program data compiled by the QuenchCode compiler `qc`: the chunk's prototype.
pub fn compile_data(vm: &mut Vm, qc: Value, program: Value, name: &str) -> Result<Proto, String> {
    let forms = chunk(vm, qc, program)?;
    compile_chunk(vm, &forms, name)
}

/// QuenchCode `src` compiled by the QuenchCode compiler `qc` (see `compiler`).
pub fn compile(vm: &mut Vm, qc: Value, src: &[u8], name: &str) -> Result<Proto, String> {
    let forms = crate::qc::expand::expand_all(&read_all(src)?)?;
    let data = vm.from_tree(&Tree::List(forms.iter().map(source_data).collect()));
    compile_data(vm, qc, data, name)
}

/// Program data as source: a string is a symbol, `(quote "s")` a string literal.
pub fn tree(vm: &mut Vm, v: Value) -> Tree {
    if let Some(s) = vm.str_bytes(v) {
        return crate::qc::reader::atom(&String::from_utf8_lossy(s));
    }
    if crate::qc::vm_heap::kind(v) != "table" {
        return crate::qc::heap::Heap::tree(vm, v).unwrap_or_else(|| atom(v));
    }
    let items = vm.items(v);
    let quoted = items.len() == 2 && vm.str_bytes(items[0]) == Some(b"quote");
    match items.get(1) {
        Some(&d) if quoted => match datum(vm, d) {
            Tree::List(l) => Tree::List(vec![Tree::Sym("quote".into()), Tree::List(l)]),
            s => s,
        },
        _ => Tree::List(items.into_iter().map(|x| tree(vm, x)).collect()),
    }
}

/// Quoted data as written: a string is a string literal.
fn datum(vm: &mut Vm, v: Value) -> Tree {
    if let Some(s) = vm.str_bytes(v) {
        return Tree::Str(s.to_vec());
    }
    if crate::qc::vm_heap::kind(v) != "table" {
        return tree(vm, v);
    }
    let items = vm.items(v);
    Tree::List(items.into_iter().map(|x| datum(vm, x)).collect())
}

fn atom(v: Value) -> Tree {
    if v.is_int() {
        Tree::Int(v.as_int())
    } else if v.is_float() {
        Tree::Float(v.as_float())
    } else if v == Value::TRUE || v == Value::FALSE {
        Tree::Bool(v == Value::TRUE)
    } else {
        Tree::Nil
    }
}

