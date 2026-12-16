//! Vm dispatch: field access.

use super::*;
use crate::staged::{Strict, Sloppy};

impl Vm {
    pub(in crate::vm) fn module_import_value(
        &self,
        program: ProgramId,
        function: u32,
        slot: usize,
    ) -> Option<Value> {
        if function != super::super::ROOT_FUNCTION_ID {
            return None;
        }
        let slot = u16::try_from(slot).ok()?;
        match self.programs.module_import(program, slot)? {
            ModuleImport::Value(value) => Some(value),
            ModuleImport::Binding(program, binding, fallback) => {
                let Some(environment) = self.programs.module_environment(program) else {
                    return Some(fallback);
                };
                let value = self
                    .heap
                    .environment_slot(environment, usize::from(binding));
                Some(match value {
                    Some(Value::DELETED) if !fallback.is_undefined() => fallback,
                    None => fallback,
                    Some(value) => value,
                })
            }
        }
    }

    /// The value a read `i` wrote to its result register, stored to `this` through the fused field sink of its
    /// nested lookup (the sink's cache site, under the frame's field source).
    pub(super) fn store_field_sink(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
    ) -> Result<(), JsError> {
        let lookup = i
            .field_lookup()
            .ok_or_else(|| JsError::validation("invalid nested field lookup encoding".into()))?;
        let crate::bytecode::FieldLookup::Site(site) = lookup else {
            unreachable!("field sink is only attached to nested field lookup")
        };
        let sink = p.field_sites[site].sink.expect("fused field sink");
        let value = self.read(f, i.result_register());
        let strict = p.function(self.frames[f].function as usize).strict;
        self.with_field_source(f, site, crate::bytecode::FieldPart::Sink, |vm| {
            match strict {
                true => vm.set_field_cached::<Strict>(p, vm.frames[f].this, sink.0, value, sink.1),
                false => vm.set_field_cached::<Sloppy>(p, vm.frames[f].this, sink.0, value, sink.1),
            }
        })
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn resolve_operand(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        operand: Operand,
    ) -> Result<Value, JsError> {
        match operand.decode() {
            Some(crate::bytecode::OperandRef::Register(register)) => {
                Ok(self.read(frame, register))
            }
            Some(crate::bytecode::OperandRef::Constant(index)) => {
                debug_assert_eq!(self.frames[frame].program, self.active.program);
                self.active_constant(usize::from(index))
                    .ok_or_else(|| {
                        JsError::validation("constant operand is outside program".into())
                    })
            }
            Some(crate::bytecode::OperandRef::Field(index)) => {
                self.resolve_field(p, frame, usize::from(index))
            }
            Some(crate::bytecode::OperandRef::Local(slot)) => {
                let slot = usize::from(slot);
                // A plain slot is exactly what `LoadLocalPlain` reads.
                if p.function(self.frames[frame].function as usize)
                    .plain_local(p, slot)
                {
                    return Ok(self.frames[frame].locals[slot]);
                }
                self.load_local_binding(p, VarOwner::Frame(frame), slot, None)
            }
            None => unreachable!("two-bit operand tag"),
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn with_field_source<T>(
        &mut self,
        frame: usize,
        site: usize,
        part: crate::bytecode::FieldPart,
        run: impl FnOnce(&mut Self) -> Result<T, JsError>,
    ) -> Result<T, JsError> {
        let previous = self.frames[frame].source_field.replace((site, part));
        let result = run(self);
        self.frames[frame].source_field = previous;
        result
    }

    pub(in crate::vm) fn resolve_field(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        site: usize,
    ) -> Result<Value, JsError> {
        let site_id = site;
        let site = p.field_sites[site_id];
        let base = self.resolve_field_base(p, frame, site.base)?;
        if self.specialized_operations_enabled(p)
            && self.field_site_runs_no_guest(&site)
            && let Some(value) = self.nested_field_without_guest(
                p,
                &site,
                base,
                crate::vm::field_entries::EMPTY_CACHE,
                |_| {},
            )
        {
            return Ok(value);
        }
        let value =
            self.with_field_source(frame, site_id, crate::bytecode::FieldPart::First, |vm| {
                vm.get_field_cached(p, base, site.first.0, site.first.1)
            })?;
        match site.second {
            Some((atom, cache)) => {
                self.with_field_source(frame, site_id, crate::bytecode::FieldPart::Second, |vm| {
                    vm.get_field_cached(p, value, atom, cache)
                })
            }
            None => Ok(value),
        }
    }
}
