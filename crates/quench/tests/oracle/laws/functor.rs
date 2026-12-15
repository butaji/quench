//! The functor laws: a no-op row changes nothing, and two copies of a program composed as one function print what
//! calling them in turn prints.

use super::*;

/// `program` with an empty statement after it: the algebra's unit, a no-op row. It must change nothing observable.
pub(super) fn functor_identity(program: &Program) -> Result<Verdict, Violation> {
    let source = program.source();
    if program.v8 {
        return Ok(Verdict::NotApplicable("a V8 bench"));
    }
    let with_noop = format!("{}\n;", source.text);
    let noop = Source {
        text: &with_noop,
        extension: source.extension,
    };
    let breaches = std::iter::once("")
        .chain(CAP_FLAGS)
        .filter_map(|flag| {
            identity_residual_breach(flag, &traced_run(flag, source), &traced_run(flag, noop))
        })
        .collect();
    judge(Law::FunctorIdentity, program, breaches)
}

/// A no-op row breaks identity when it changes the answer, or adds or removes a residual install.
fn identity_residual_breach(flag: &str, bare: &Traced, with_noop: &Traced) -> Option<String> {
    if bare.observation != with_noop.observation {
        Some(format!(
            "{flag:?}: the no-op changed {:?} to {:?}",
            bare.observation, with_noop.observation
        ))
    } else {
        let (before, after) = (installs(&bare.trace), installs(&with_noop.trace));
        (before != after)
            .then(|| format!("{flag:?}: {before} installs bare, {after} with the no-op"))
    }
}

/// `h = x => f(g(x))` where `f` and `g` are two copies of the program as one-argument functions. The composition
/// crosses two call boundaries, which the scoped `composition` check does not.
fn functor_composed(text: &str) -> String {
    format!(
        "const g = (x) => {{\n{text}\n}};\nconst f = (x) => {{\n{text}\n}};\nconst h = (x) => f(g(x));\nh(0);"
    )
}

pub(super) fn functor_composition(program: &Program) -> Result<Verdict, Violation> {
    let source = program.source();
    if let Some(reason) = composable_skip(program) {
        return Ok(Verdict::NotApplicable(reason));
    }
    let alone = Interpreter.run(source);
    if !matches!(alone.outcome, Outcome::Returned(_)) {
        return Ok(Verdict::NotApplicable(
            "the program does not return when run alone",
        ));
    }
    let composed_text = functor_composed(source.text);
    let composed = Source {
        text: &composed_text,
        extension: source.extension,
    };
    let expected = format!("{}{}", alone.output, alone.output);
    let breaches = caps()
        .into_iter()
        .filter_map(|run| {
            let observed = run.run_dyn(composed);
            let agrees = observed.output == expected;
            let declined = matches!(observed.outcome, Outcome::Refused(_));
            let printed = observed.output;
            let tier = run.tier();
            (!agrees && !declined)
                .then(|| format!("{tier:?}: composed printed {printed:?}, expected {expected:?}"))
        })
        .collect();
    judge(Law::FunctorComposition, program, breaches)
}
