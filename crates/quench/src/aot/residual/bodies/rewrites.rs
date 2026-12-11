//! The rewrites of a function's bodies that the solve makes once the facts they rest on are known (`Bodies::folded`,
//! `unrolled`, `enumerated`, `overwriting`, `split_folded`): each changes one function's code and keeps its sites,
//! truncation, index and literals in step with it.

use super::super::kinds::{Analysis, Val};
use super::index::Index;
use super::{Bodies, literals};
use quench_runtime::bytecode::{ResidualProgram, Traits, WideInstruction, unfold};
use quench_runtime::compile::aot_facts::truncated;

impl Bodies {
    /// `analysis`'s bodies with each capture read of a binding every store fills with one int32 constant (the
    /// environment's kind, joined over every store, is that one value) as the load of the constant
    /// (`unfold::constant_capture`): fact elimination, so the read costs nothing and a small method that reads a
    /// module's constants is a leaf that unfolds (`leaf`). A constant the table lacks (`~4`) joins it. `None` where no
    /// read folds.
    pub(in crate::aot::residual) fn folded(
        program: &mut ResidualProgram,
        analysis: &Analysis,
    ) -> Option<Self> {
        let mut bodies = analysis.bodies.clone();
        let mut any = false;
        for function in 0..bodies.code.len() {
            for pc in 0..bodies.code[function].len() {
                let instruction = bodies.code[function][pc];
                if let Some(folded) = folded_read(program, analysis, function, instruction) {
                    bodies.code[function][pc] = folded;
                    any = true;
                }
            }
        }
        if any {
            bodies.truncated = bodies.code.iter().map(|code| truncated(code)).collect();
            bodies.index = bodies.code.iter().map(|code| Index::of(code)).collect();
        }
        any.then_some(bodies)
    }

    /// These bodies with each loop whose trip count is static unrolled (`unroll`): a function that changes gets its sites,
    /// truncation and index again, and the literals are those of the code it now has.
    pub(in crate::aot::residual) fn unrolled(mut self, program: &mut ResidualProgram) -> Self {
        for function in 0..self.code.len() {
            let shape = self.shape(program, function);
            let unrolled = super::super::unroll::unrolled(
                program,
                &self.code[function],
                &self.sites[function],
                shape,
            );
            if let Some((code, sites)) = unrolled {
                self.truncated[function] = truncated(&code);
                self.index[function] = Index::of(&code);
                self.code[function] = code;
                self.sites[function] = sites;
            }
        }
        self.literals = literals(&self.code);
        self
    }

    /// These bodies with each `for-in` a solve proved enumerates a literal's keys unrolled (`enumerate`), as `unrolled`
    /// leaves them; a function with handlers keeps its loops, whose pcs its handlers' ranges name.
    pub(in crate::aot::residual) fn enumerated(
        mut self,
        program: &mut ResidualProgram,
        enumerations: &[super::super::enumerate::Enumeration],
    ) -> Self {
        for function in 0..self.code.len() {
            if self.shape(program, function).guarded {
                continue;
            }
            let code = (
                self.code[function].as_slice(),
                self.sites[function].as_slice(),
            );
            if let Some((code, sites)) =
                super::super::enumerate::enumerated(program, code, function as u32, enumerations)
            {
                self.truncated[function] = truncated(&code);
                self.index[function] = Index::of(&code);
                self.code[function] = code;
                self.sites[function] = sites;
            }
        }
        self.literals = literals(&self.code);
        self
    }

    /// These bodies with the literal fields `overwrites` names held dead (`overwritten`).
    pub(in crate::aot::residual) fn overwriting(
        mut self,
        overwrites: &[super::super::overwritten::Overwritten],
    ) -> Self {
        self.overwrites = overwrites.to_vec();
        self
    }

    /// Whether literal `site` of `function` defines field `atom` only for a callee to overwrite it first.
    pub(in crate::aot::residual) fn overwritten(
        &self,
        function: u32,
        site: usize,
        atom: u32,
    ) -> bool {
        self.overwrites
            .iter()
            .any(|o| (o.function, o.site as usize) == (function, site) && o.atoms.contains(&atom))
    }

    /// These bodies with each `split` of constants folded to its pieces (`split_fold`).
    pub(in crate::aot::residual) fn split_folded(mut self, program: &mut ResidualProgram) -> Self {
        for function in 0..self.code.len() {
            if let Some(code) = super::super::split_fold::folded(program, &self.code[function]) {
                self.truncated[function] = truncated(&code);
                self.index[function] = Index::of(&code);
                self.code[function] = code;
            }
        }
        self.literals = literals(&self.code);
        self
    }

    fn shape(&self, program: &ResidualProgram, function: usize) -> super::super::unroll::Shape {
        super::super::unroll::Shape {
            registers: self.registers[function],
            argc: self.argc.get(function).copied().flatten(),
            guarded: !program
                .function(self.origin[function] as usize)
                .handlers
                .is_empty(),
        }
    }

    /// Gives `function` the code `spliced` unfolds (`splice::unfolded_into`); each call of it that runs a copy names the
    /// pc its instruction moved to.
    pub(in crate::aot::residual) fn set_spliced(
        &mut self,
        function: usize,
        spliced: super::super::splice::Spliced,
    ) {
        for clone in self
            .clones
            .iter_mut()
            .filter(|clone| clone.caller as usize == function)
        {
            clone.pc = spliced.starts[clone.pc as usize];
        }
        self.truncated[function] = truncated(&spliced.code);
        self.index[function] = Index::of(&spliced.code);
        self.code[function] = spliced.code;
        self.sites[function] = spliced.sites;
        self.registers[function] = spliced.registers;
        self.allocating[function] = spliced.allocating;
    }

    /// Recomputes the object literal sites (`literals`) after a change of code.
    pub(in crate::aot::residual) fn relist_literals(&mut self) {
        self.literals = literals(&self.code);
    }
}

/// The load of the constant that `instruction`, a capture read of `function`, folds to: the constant's load where its
/// capture's kind is one int32 that every store holds (`unfold::constant_capture`), else `None`.
fn folded_read(
    program: &mut ResidualProgram,
    analysis: &Analysis,
    function: usize,
    instruction: WideInstruction,
) -> Option<WideInstruction> {
    if !instruction.op().traits().has(Traits::CAPTURE_LOAD) {
        return None;
    }
    let scopes = super::super::heap::scopes(
        &analysis.facts,
        function as u32,
        instruction.capture_depth(),
    );
    let kind = scopes.last().and_then(|scope| {
        analysis
            .facts
            .env
            .get(*scope as usize)?
            .get(usize::from(instruction.capture_slot()))
    });
    let Some(Val::Int(range)) = kind else {
        return None;
    };
    if range.min != range.max {
        return None;
    }
    program
        .number_constant(range.min as f64)
        .and_then(|at| unfold::constant_capture(instruction, at))
}
