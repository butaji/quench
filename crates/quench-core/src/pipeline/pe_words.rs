//! The partial evaluator on words, the default; `QUENCH_DEV=pe-eval` selects the term path. The
//! DSL's `pe-program-with` is printed as a residual program, with the closures it can reach and the
//! DSL's values as globals, and run on a word heap of its own. The term evaluator stays the
//! reference: both must print the same residual. What the term side reads after a specialization
//! (the facts, and `pe-state` for the library artifact and the QUENCH_TRACE origins) is exported
//! back into the machine.

use rustc_hash::FxHashSet;

use crate::domain::Domain;
use crate::heap::Heap;
use crate::repr::word::Boxed;
use crate::kernel::Machine;
use crate::residual::exec::{Callee, invoke, run_main};
use crate::residual::seed::ProgramCode;
use crate::residual::{self, Program, State};
use crate::term::{NodeRef, Sym, T};
use crate::trace::Phases;
use super::finish;

/// The DSL entry: `(pe-program-with e installs library skip)`, the first projection.
const ENTRY: &str = "pe-program-with";
/// The DSL cell of the partial evaluator's state (`pe-state`), exported after a run.
const STATE: &str = "pe-state";
/// The parameters of the printed entry, in call order.
const PARAMS: [&str; 4] = ["e", "installs", "library", "skip"];

/// The residual of `e` with the installs it needs and the library seeded, computed on words.
/// Equal to `pipeline::specialize` on the term path. `form` is the partial evaluator's compiled
/// form when one is shipped (`compiled`); without it the program is printed here.
pub fn specialize(m: &mut Machine, e: T, installs: T, library: T, clock: &Phases, keep: bool, form: Option<&ProgramCode>, library_words: Option<std::ops::Range<usize>>) -> Result<T, String> {
    let mut pe = Heap::new();
    residual::transfer(m, &mut pe);
    fill_globals(m, &mut pe);
    clock.mark("spec.setup", m.store.live());
    let program = match form {
        Some(form) => residual::seed::restore_program(&m.store, &mut pe, form)?,
        None => print(m, &mut pe)?,
    };
    clock.mark("spec.compile", m.store.live());
    let mut st = State::new(pe);
    // The arguments are made after `run_main`, which may collect: a word held in a Rust local
    // across a call is not a root.
    let entry = finish(run_main(&program, &mut st))?;
    clock.mark("spec.init", m.store.live());
    let skip_term = if library_words.is_some() { m.store.int(1) } else { m.store.nil };
    let [e, installs, skip] = [e, installs, skip_term].map(|t| st.heap.from_term(&m.store, t));
    let library = match library_words {
        Some(range) => st.heap.graft(&m.store.image_bytes()[range]).ok_or("the library image does not graft")?,
        None => st.heap.from_term(&m.store, library),
    };
    let args = [e, installs, library, skip];
    clock.mark("spec.args", m.store.live());
    let start = st.stack.len();
    st.stack.extend_from_slice(&args);
    let result = finish(invoke(&program, &mut st, Callee::Value(entry), start))?;
    if crate::residual::counters::on() {
        crate::residual::counters::report_funcs(&st.counts, &program);
    }
    clock.mark("spec.pe", m.store.live());
    let code = st.heap.to_term(result, &mut m.store);
    clock.mark("spec.to_term", m.store.live());
    if keep {
        export_kept(m, &st.heap, clock);
    }
    Ok(code)
}

/// Exports the partial evaluator's state for the words path (`keep`).
fn export_kept(m: &mut Machine, heap: &Heap, clock: &Phases) {
    export(m, heap);
    clock.mark("spec.export", m.store.live());
}

/// Every DSL value the machine holds, as a word: a closure as its data (`(closure params body ())`),
/// which is what the partial evaluator reads through `global`.
pub(super) fn fill_globals(m: &Machine, pe: &mut Heap) {
    for (&s, &v) in &m.globals {
        let word = pe.from_term(&m.store, v);
        pe.define_global(m.store.name(s), word);
    }
}

/// The DSL program the entry needs, printed: every global closure it reaches as a definition, and
/// the entry itself as `main` (last), a closure that takes the three arguments.
fn program_forms(m: &mut Machine) -> Vec<T> {
    let mut forms = Vec::new();
    for (name, params, body) in reachable(m, ENTRY) {
        let name = m.store.name(name).to_owned();
        let name = m.store.atom(&name);
        let f = m.store.app("fn", &[params, body]);
        forms.push(m.store.app("define", &[name, f]));
    }
    let [e, installs, library, skip] = PARAMS.map(|p| m.store.atom(p));
    let call = m.store.app(ENTRY, &[e, installs, library, skip]);
    let params = m.store.list(&[e, installs, library, skip]);
    forms.push(m.store.app("fn", &[params, call]));
    forms
}

fn print(m: &mut Machine, pe: &mut Heap) -> Result<Program, String> {
    let forms = program_forms(m);
    let program = m.store.app("do", &forms);
    residual::compile_program(&m.store, pe, program, false, residual::Leaves::Call)
}

/// The partial evaluator's compiled program (`ProgramCode`): the DSL program printed with every
/// function as register code. `None` when a function has none; the program is then printed per run.
#[must_use]
pub fn compiled(m: &mut Machine) -> Option<ProgramCode> {
    let mut pe = Heap::new();
    residual::transfer(m, &mut pe);
    fill_globals(m, &mut pe);
    let printed = print(m, &mut pe).ok()?;
    residual::seed::program_code(&printed)
}

/// The closures `root` reaches through global names: `(name params body)`, each once.
fn reachable(m: &mut Machine, root: &str) -> Vec<(Sym, T, T)> {
    let mut todo = vec![m.store.sym(root)];
    let mut seen = FxHashSet::default();
    let mut out = Vec::new();
    while let Some(s) = todo.pop() {
        if !seen.insert(s) {
            continue;
        }
        let Some(&v) = m.globals.get(&s) else { continue };
        let Some(&[head, params, body, env]) = m.store.items(v) else { continue };
        if !m.store.is(head, "closure") || m.store.items(env).is_none_or(|e| !e.is_empty()) {
            continue;
        }
        let mut names = Vec::new();
        mentioned(&m.store, body, &mut names);
        todo.extend(names);
        out.push((s, params, body));
    }
    out
}

/// The symbols `t` names outside its quotes: the globals it may call or read.
pub(super) fn mentioned(store: &crate::term::Store, t: T, out: &mut Vec<Sym>) {
    match store.node(t) {
        NodeRef::Sym(s) => out.push(s),
        NodeRef::List(items) if !items.first().is_some_and(|&h| store.is(h, "quote")) => {
            for &i in items.iter() {
                mentioned(store, i, out);
            }
        }
        _ => {}
    }
}

/// What the term side reads after a specialization: the facts, and the cells of `pe-state`.
fn export(m: &mut Machine, pe: &Heap) {
    pe.export_facts(m);
    let sym = m.store.sym(STATE);
    let Some(addr) = m.globals.get(&sym).and_then(|&v| m.store.as_int(v)) else { return };
    let Some(cell) = Boxed::int_word(addr).and_then(|w| pe.cell_addr(w)).and_then(|a| pe.cell_items(a)) else { return };
    let Ok(addr) = usize::try_from(addr) else { return };
    let words: Vec<T> = cell.iter().map(|&w| pe.to_term(w, &mut m.store)).collect();
    if let Some(slot) = m.heap.get_mut(addr) {
        *slot = words;
    }
}

#[cfg(test)]
mod tests {
    use crate::dsl;
    use crate::eval;
    use crate::kernel::Machine;
    use crate::pipeline::specialize_terms;
    use crate::read;
    use crate::term::T;
    use crate::trace::Phases;

    /// The residual of `src`'s main form on the term path and on words, as text. Each path has a
    /// machine of its own: the gensym counter is state, and both start from the same boot.
    fn residuals(src: &str) -> (String, String) {
        let terms = residual_on(src, |m, main, nil| specialize_terms(m, main, nil, nil));
        let words = residual_on(src, |m, main, nil| super::specialize(m, main, nil, nil, &Phases::start(), true, None, None));
        (terms, words)
    }

    fn residual_on(src: &str, specialize: impl Fn(&mut Machine, T, T) -> Result<T, String>) -> String {
        let mut m = dsl::boot().expect("the DSL boots");
        let forms = read::read_all(&mut m.store, src).expect("the source reads");
        let (&main, module) = forms.split_last().expect("a main form");
        for &form in module {
            eval::eval(&mut m, form).expect("a module form evaluates");
        }
        let nil = m.store.nil;
        let code = specialize(&mut m, main, nil).expect("the program specializes");
        read::print(&m.store, code)
    }

    /// The residual with the compiled form restored equals the residual of the printed program.
    #[test]
    fn restored_form_residual_matches_the_printed_program() {
        let src = "(define sum (fn (xs) (fold (fn (acc x) (+ acc x)) 0 xs))) (define twice (fn (f x) (f (f x)))) (twice (fn (y) (+ y 1)) (sum (list 1 2 3)))";
        let restored = residual_on(src, |m, main, nil| {
            let form = super::compiled(m).expect("the form builds");
            super::specialize(m, main, nil, nil, &Phases::start(), true, Some(&form), None)
        });
        let printed = residual_on(src, |m, main, nil| super::specialize(m, main, nil, nil, &Phases::start(), true, None, None));
        assert_eq!(restored, printed);
    }

    #[test]
    fn fib_residual_matches_the_term_path() {
        let (terms, words) = residuals("(define fib (fn (n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2)))))) (fib 25)");
        assert_eq!(terms, words);
    }

    #[test]
    fn closures_and_lists_residual_match_the_term_path() {
        let src = "(define sum (fn (xs) (fold (fn (acc x) (+ acc x)) 0 xs))) (define twice (fn (f x) (f (f x)))) (twice (fn (y) (+ y 1)) (sum (list 1 2 3)))";
        let (terms, words) = residuals(src);
        assert_eq!(terms, words);
    }

    /// The gensym counter a words run leaves in `pe-state` reaches the term side, so a library
    /// artifact built from it keeps the program's residual names apart from the library's.
    #[test]
    fn export_carries_the_gensym_counter() {
        let mut m = dsl::boot().expect("the DSL boots");
        let main = read::read(&mut m.store, "(fn (x) (+ x 1))").expect("the source reads");
        let nil = m.store.nil;
        super::specialize(&mut m, main, nil, nil, &Phases::start(), true, None, None).expect("the program specializes");
        let load = read::read(&mut m.store, "(load pe-state 0)").expect("the load reads");
        let counter = eval::eval(&mut m, load).expect("the counter loads");
        assert!(m.store.as_int(counter).is_some_and(|n| n > 0));
    }
}
