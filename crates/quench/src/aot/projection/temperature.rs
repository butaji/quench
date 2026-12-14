//! How often each function of the image runs, decided from the solve alone. A body that runs once is compiled at the
//! cheap level (`CompileLevel::Quick`, its own ISA), so the image's compile time goes to the code that runs in loops,
//! which is compiled at the full level. The solver proves it per body (`Abstract::runs_once`): the entry body or a
//! body only called from the entry's allocation prefix, holding no loop. Every other body is hot. This is the one
//! place the decision is made; `module::define` takes the level from it.
use quench_emit::jit_backend::CompileLevel;
use quench_runtime::staged::abstract_stage::Abstract;

/// How often a body runs in a run of the image: `Once` at most once, with no instruction repeated; `Hot` any number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Temperature {
    Once,
    Hot,
}

impl Temperature {
    /// The temperature of body `index`, as the solve `stage` proves it.
    pub(super) fn of(stage: &Abstract, index: u32) -> Self {
        match stage.runs_once(index) {
            true => Self::Once,
            false => Self::Hot,
        }
    }

    /// The compile level of a body of this temperature: the cheap pipeline for `Once`, the module's full one for `Hot`.
    pub(super) const fn level(self) -> CompileLevel {
        match self {
            Self::Once => CompileLevel::Quick,
            Self::Hot => CompileLevel::Optimized,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quench_runtime::Engine;
    use quench_runtime::ResidualProgram;
    use quench_runtime::staged::DecodeContext;
    use std::collections::HashMap;

    fn name_of(program: &ResidualProgram, index: usize) -> Option<String> {
        let function = program.function(index);
        function
            .name
            .or(function.inferred_name)
            .and_then(|atom| program.atoms.get(atom as usize))
            .map(ToString::to_string)
    }

    /// The entry body's temperature, and each named function's, as the projection's solve proves them of `source`.
    fn temperatures(source: &str) -> (Temperature, HashMap<String, Temperature>) {
        let program = Engine::specialize_module(source, "temperature.mjs")
            .map_err(|diagnostics| diagnostics.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))
            .expect("the source compiles");
        let mut stage = super::super::node_realm("temperature.mjs");
        let (entry, _solved, _exported) =
            super::super::module::solve(&mut stage, &program, DecodeContext::of(&program), &[], &[]);
        let named = (0..program.function_count())
            .filter_map(|index| Some((name_of(&program, index)?, Temperature::of(&stage, index as u32))))
            .collect();
        (Temperature::of(&stage, entry), named)
    }

    #[test]
    fn a_body_called_before_any_loop_runs_once() {
        let (entry, named) = temperatures("function cold(n) { return n * 2; }\nexport const first = cold(1);\n");
        assert_eq!(entry, Temperature::Once);
        assert_eq!(named["cold"], Temperature::Once);
    }

    #[test]
    fn a_body_called_in_a_loop_is_hot() {
        let (entry, named) = temperatures(
            "function hot(n) { return n + 1; }\nlet total = 0;\nfor (let i = 0; i < 10; i++) total = hot(total);\nexport { total };\n",
        );
        assert_eq!(entry, Temperature::Hot);
        assert_eq!(named["hot"], Temperature::Hot);
    }
}
