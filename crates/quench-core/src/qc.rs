//! QuenchCode, the `.qc` front end. A QuenchCode file is a module and a main form: every form
//! but the last is loaded into the machine as the DSL modules are (definitions, rules,
//! lattices), and the last form is the program, run by the same path as every other front end
//! (`pipeline`). The DSL itself is QuenchCode loaded this way (`dsl::boot`).

use crate::eval;
use crate::kernel::Machine;
use crate::pipeline;
use crate::read;
use crate::term::T;
use crate::trace::Phases;

/// How the main form runs: specialized and printed to words (the default), on the reference
/// term evaluator (for comparing the two), or only specialized and reported (`--profile-check`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Words,
    Eval,
    Check,
}

/// Loads `src`'s module forms into `m` and runs its main form; returns the main form's value.
pub fn run_source(m: &mut Machine, src: &str, mode: Mode, clock: &Phases) -> Result<T, String> {
    let forms = read::read_all(&mut m.store, src).map_err(|e| format!("syntax: {e:?}"))?;
    let Some((&main, module)) = forms.split_last() else { return Ok(m.store.nil) };
    let pins = m.pinned.len();
    m.pinned.extend_from_slice(&forms);
    let result = load_and_run(m, module, main, mode, clock);
    m.pinned.truncate(pins);
    result
}

fn load_and_run(m: &mut Machine, module: &[T], main: T, mode: Mode, clock: &Phases) -> Result<T, String> {
    for &form in module {
        eval::eval(m, form).map_err(|f| pipeline::fault_message(m, f))?;
    }
    clock.mark("front-end", m.store.live());
    match mode {
        Mode::Words => pipeline::run_words(m, main, clock, None),
        Mode::Check => pipeline::check(m, main, clock, None).map(|()| m.store.nil),
        Mode::Eval => {
            let v = eval::eval(m, main).map_err(|f| pipeline::fault_message(m, f));
            clock.mark("eval", m.store.live());
            v
        }
    }
}
