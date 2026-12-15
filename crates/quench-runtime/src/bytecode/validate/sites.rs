//! The checks of a program's site tables: method, field, object and literal, RegExp and argument sites.

use super::*;
use crate::bytecode::control_flow::instruction_at;

impl ResidualProgram {
    #[inline]
    pub(super) fn validate_sites(&self, source_end: Option<usize>) -> Result<(), String> {
        self.validate_method_sites()?;
        self.validate_field_sites(source_end)?;
        self.validate_object_and_literal_sites()?;
        self.validate_regexp_sites_and_arguments()
    }

    pub(super) fn validate_method_sites(&self) -> Result<(), String> {
        for site in &self.method_sites {
            if !atom_in_bounds(site.atom, self.atoms.len())
                || !cache_in_bounds(site.cache_site, self.cache_sites.get())
                || (site.argument_start as usize)
                    .checked_add(site.argument_count as usize)
                    .is_none_or(|end| end > self.method_arguments.len())
                || site.receiver_path.get().is_some_and(|(atom, cache)| {
                    !atom_in_bounds(atom, self.atoms.len())
                        || !cache_in_bounds(cache, self.cache_sites.get())
                })
            {
                return Err("invalid method site".into());
            }
        }
        Ok(())
    }

    pub(super) fn validate_field_sites(&self, source_end: Option<usize>) -> Result<(), String> {
        for site in &self.field_sites {
            if site
                .source_offsets()
                .into_iter()
                .flatten()
                .any(|offset| source_end.is_some_and(|end| offset as usize > end))
                || !field_base_in_bounds(site.base.0, REGISTER_MASK, 0)
                || !atom_in_bounds(site.first.0, self.atoms.len())
                || !cache_in_bounds(site.first.1, self.cache_sites.get())
                || site.second.is_some_and(|(atom, cache)| {
                    !atom_in_bounds(atom, self.atoms.len())
                        || !cache_in_bounds(cache, self.cache_sites.get())
                })
                || site.sink.is_some_and(|(atom, cache)| {
                    !atom_in_bounds(atom, self.atoms.len())
                        || !cache_in_bounds(cache, self.cache_sites.get())
                })
            {
                return Err("invalid field site".into());
            }
        }
        Ok(())
    }

    pub(super) fn validate_object_and_literal_sites(&self) -> Result<(), String> {
        for site in &self.object_sites {
            if site
                .atoms
                .iter()
                .any(|atom| !atom_in_bounds(*atom, self.atoms.len()))
            {
                return Err("invalid object site".into());
            }
        }
        for template in &self.literal_templates {
            if !self.literal_template_is_valid(template) {
                return Err("invalid literal template".into());
            }
        }
        Ok(())
    }

    /// The RegExp literal sites and the method argument registers, the last checks of a program.
    pub(super) fn validate_regexp_sites_and_arguments(&self) -> Result<(), String> {
        for site in &self.regexp_literal_sites {
            if !matches!(
                self.constants.get(site.pattern_constant as usize),
                Some(super::super::Constant::String(_))
            ) || !matches!(
                self.constants.get(site.flags_constant as usize),
                Some(super::super::Constant::String(_))
            ) {
                return Err("invalid RegExp literal site".into());
            }
        }
        if self
            .method_arguments
            .iter()
            .any(|register: &Register| register.raw() > REGISTER_MASK)
        {
            return Err("invalid method argument register".into());
        }
        Ok(())
    }

    /// Whether `steps` name only this program's constants and object sites and, run over
    /// a stack, never take more values than it holds and leave exactly one.
    pub(super) fn literal_template_is_valid(&self, steps: &[super::super::LiteralStep]) -> bool {
        let mut depth = 0usize;
        for step in steps {
            let (taken, valid) = match *step {
                super::super::LiteralStep::Constant(index) => {
                    (0, (index as usize) < self.constants.len())
                }
                super::super::LiteralStep::Int(_) => (0, true),
                super::super::LiteralStep::Array(count) => (count as usize, true),
                super::super::LiteralStep::Object(site) => {
                    match self.object_sites.get(site as usize) {
                        Some(site) => (site.atoms.len(), true),
                        None => (0, false),
                    }
                }
                super::super::LiteralStep::Json(start) => {
                    (0, self.data_literal_text(start).is_some())
                }
            };
            if !valid || taken > depth {
                return false;
            }
            depth = depth - taken + 1;
        }
        depth == 1
    }

    pub(super) fn validate_selective_capture_owners(&self) -> Result<(), String> {
        // JavaScript captures are addressed through the function-parent chain.
        // Wasm uses the same opcodes for slots in its separate instance
        // environment, whose layout is validated by the Wasm module loader.
        if self.kind == super::super::ProgramKind::Wasm {
            return Ok(());
        }
        for (function_id, function) in self.functions.iter().enumerate() {
            for instruction in function
                .code
                .iter()
                .filter_map(|packed| instruction_at(function, *packed))
                .chain(function.wide.iter().copied())
            {
                if !instruction.op().addresses_capture() {
                    continue;
                }
                let owner = self.capture_owner(function_id, instruction)?;
                self.check_captured_slot(function_id, owner, instruction)?;
            }
        }
        Ok(())
    }

    /// The function whose frame `instruction` captures from: its parent chain, walked by the
    /// capture depth.
    fn capture_owner(
        &self,
        function_id: usize,
        instruction: super::super::WideInstruction,
    ) -> Result<usize, String> {
        let mut owner = function_id;
        let depth = usize::from(instruction.capture_depth()) + 1;
        for _ in 0..depth {
            let Some(parent) = self.functions[owner].parent else {
                return Err(format!(
                    "function {function_id} captures outside its ancestor chain"
                ));
            };
            owner = parent as usize;
        }
        Ok(owner)
    }

    /// Checks the slot `instruction` captures from function `owner`: in its range, and in its
    /// selective layout when it has one.
    fn check_captured_slot(
        &self,
        function_id: usize,
        owner: usize,
        instruction: super::super::WideInstruction,
    ) -> Result<(), String> {
        if usize::from(instruction.capture_slot()) >= usize::from(self.functions[owner].locals) {
            return Err(format!(
                "function {function_id} captures an out-of-range slot in function {owner}"
            ));
        }
        if let Some(captured) = &self.functions[owner].selective_capture_slots
            && captured.binary_search(&instruction.capture_slot()).is_err()
        {
            return Err(format!(
                "function {function_id} captures a slot omitted by function {owner}'s selective layout"
            ));
        }
        Ok(())
    }
}
