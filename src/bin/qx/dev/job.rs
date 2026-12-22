//! `qx job TIER KIND FILE [ARGS...]`: one program on one tier of the kernel, its outcome on stdout (the
//! value as `show` prints it, or `error: MESSAGE`). `qx check` (qc/qx/check/) runs these as its jobs.
//!
//! KIND is how FILE becomes a KQ term: `kq` (a term), `surface` (surface QC, expanded by surface.qc),
//! `lua` (a Lua chunk, run with ARGS), `js` (a script), `lua-main` (a program on the Lua language with its parser
//! bound as `lua-parser-fn`: the quench binary's Lua entry), `random` (FILE is the index of one of
//! qc/kernel/gen.qc's programs). TIER is `cek`, `bc`, `meta` (eval.qc on bc), `mix` (the residual with
//! nothing static, on the CEK), `p1` (a Lua chunk's residual with its arguments dynamic, on the CEK), `residual` (that residual itself)
//! `data` (bc, the value written to read back as data), `term` (the term itself) or `free` (a Lua chunk's
//! term with `argv` free, the subject of P1).

use ql::kernel::{Value, show, text, write};

use super::jstree;
use super::lua_kernel::{compiled, expand, kq_term, kq_term_with};
use super::parse;

const EVALUATOR: &str = "qc/kernel/eval.qc";
/// The one mix: the specializer and its residual cleanup, then the binding-time analysis whose `mix`
/// drives them.
const MIX_SRC: [&str; 3] = ["qc/kernel/spec.qc", "qc/kernel/clean.qc", "qc/kernel/bta.qc"];

fn outcome(r: Result<Value, String>) -> String {
    r.map_or_else(|e| format!("error: {e}"), |v| text(&v))
}

fn cek(term: &str) -> String {
    outcome(ql::kernel::run_source(term.as_bytes()))
}

fn bc(term: &str) -> String {
    outcome(ql::kernel::run_source(term.as_bytes()))
}

/// `program` run by the evaluator, itself a KQ expression, on bytecode.
fn meta(program: &str) -> String {
    bc(&format!("(let ((run {}\n)) (run (quote {program}\n)))", compiled(EVALUATOR)))
}

/// mix of `program` under `division` (a KQ list of (name value) pairs; unlisted names are dynamic).
pub fn mix_residual(program: &str, division: &str) -> Result<Value, String> {
    let mix = expand(&format!("{}\nmix", MIX_SRC.map(compiled).join("\n")))?;
    let v = ql::kernel::run_source(format!("(let ((mix {mix}\n)) (mix (quote {program}\n) (quote {division})))").as_bytes())?;
    match &v {
        Value::Pair(p) if matches!(&p.0, Value::Sym(s) if &**s == "mix-error") => Err(show(&p.1)),
        _ => Ok(v),
    }
}

/// The Lua arguments every corpus chunk runs with.
pub const LUA_ARGS: &[&str] = &["1", "1", "1"];

/// The term of FILE as KIND, and for a Lua chunk the term with its arguments left free (`argv`).
fn term(kind: &str, file: &str, args: &[&str]) -> Result<(String, Option<String>), String> {
    if kind == "random" {
        let i: usize = file.parse().map_err(|_| format!("random: {file} is not an index"))?;
        let all = ql::kernel::run_source(expand(compiled("qc/kernel/gen.qc"))?.as_bytes())?;
        let mut rest = &all;
        for _ in 0..i {
            let Value::Pair(p) = rest else { break };
            rest = &p.1;
        }
        let Value::Pair(p) = rest else { return Err(format!("random: no program {i}")) };
        return Ok((write(&p.0), None));
    }
    let src = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    match kind {
        "kq" => Ok((String::from_utf8_lossy(&src).into_owned(), None)),
        "surface" => Ok((expand(&String::from_utf8_lossy(&src))?, None)),
        "lua" => {
            let tree = parse::tree("lua", &src, file)?;
            Ok((kq_term(&tree, args)?, Some(kq_term_with(&tree, "argv")?)))
        }
        "js" => Ok((jstree::kq_term(&jstree::kq_tree(&src, file)?)?, None)),
        "lua-main" => Ok((super::lua_kernel::main_term(&String::from_utf8_lossy(&src))?, None)),
        _ => Err(format!("no kind {kind}")),
    }
}

fn run(tier: &str, kind: &str, file: &str, args: &[&str]) -> Result<String, String> {
    let lua_args = if kind == "lua" && args.is_empty() { LUA_ARGS } else { args };
    let (t, free) = term(kind, file, lua_args)?;
    Ok(match tier {
        "cek" => cek(&t),
        "bc" => bc(&t),
        "clif" => outcome(ql::kernel::native::run(t.as_bytes())),
        "data" => ql::kernel::run_source(t.as_bytes()).map_or_else(|e| format!("error: {e}"), |v| write(&v)),
        "meta" => meta(&t),
        "mix" => mix_residual(&t, "()").map_or_else(|e| format!("error: {e}"), |r| cek(&write(&r))),
        "p1" => {
            let free = free.ok_or("p1 runs a Lua chunk")?;
            match mix_residual(&free, "()") {
                Ok(r) => cek(&format!("(let ((argv (quote ({}))))\n{})", lua_args.join(" "), write(&r))),
                Err(e) => format!("error: {e}"),
            }
        }
        "residual" => mix_residual(&free.ok_or("residual is a Lua chunk's P1")?, "()").map_or_else(|e| format!("error: {e}"), |r| write(&r)),
        "term" => t,
        "free" => free.ok_or("free prints a Lua chunk's term with argv free")?,
        _ => return Err(format!("no tier {tier}")),
    })
}

pub fn command(args: &[String]) -> Result<(), String> {
    let [tier, kind, file, rest @ ..] = args else {
        return Err("usage: qx job TIER KIND FILE [ARGS...]".into());
    };
    let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
    print!("{}", run(tier, kind, file, &rest)?);
    Ok(())
}
