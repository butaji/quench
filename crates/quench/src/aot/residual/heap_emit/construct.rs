//! A construction (`new`): an object of its class from the arena, which the constructor fills as its `this`, or a
//! built-in constructor's value (`heap::construct`).

use super::super::object_emit;
use super::*;

impl Emitter<'_, '_> {
    /// A construction of a known function: an object of its class from the arena, which the
    /// function then fills as its `this`.
    pub(in crate::aot::residual) fn construct(
        &mut self,
        pc: usize,
        state: &[Val],
        callee: Register,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let (class, record) = match kinds::register(state, callee)? {
            Val::Closure(class) => (class, None),
            // A bound closure's construction passes its maker's record, as its call does (`Emitter::called`).
            Val::Bound(function) => {
                let Held::Pointer(record) = self.read(usize::from(callee), &Val::Bound(function))
                else {
                    return Err("a bound construction of no record".into());
                };
                (function, Some(record))
            }
            Val::Constructor(intrinsic) => {
                return self.intrinsic_construct(pc, state, window, intrinsic);
            }
            callee => return Err(format!("a construction of {callee:?}")),
        };
        // The object is the class of the copy that runs (`heap::construct`), whose origin's prototype holds its defaults.
        let bodies = &self.module.analysis.bodies;
        let body = bodies.callee(self.index, pc, class);
        let object = self.allocate(
            pc,
            self.module.analysis.object_bytes(body),
            self.tagged_words(body),
        );
        self.tag(object, body);
        self.write_defaults(object, body)?;
        self.call_function(state, body, record, Some(object), window)?;
        Ok(Held::Pointer(object))
    }

    /// A construction of a built-in constructor (`heap::construct`): `new Date()`'s time, an array of holes (of a
    /// length known at run time where the site grows, else of this site's literal), an object literal, or an error.
    fn intrinsic_construct(
        &mut self,
        pc: usize,
        state: &[Val],
        window: RegisterWindow,
        intrinsic: Intrinsic,
    ) -> Result<Held, String> {
        match intrinsic {
            // `new Date()`: the time value the clock edge reads, which the Date holds whole (`Val::Date`).
            Intrinsic::Date => {
                let time = self.edge_call(Edge::TimeValue, &[])[0];
                Ok(Held::Number(time, kinds::RANK_NUMBER))
            }
            // `new Array(n)` of an n known only at run time: a growing array of n holes (`heap::construct`).
            Intrinsic::Array
                if window.count == 1
                    && self
                        .module
                        .analysis
                        .facts
                        .grown((self.index, pc as u32))
                        .is_some() =>
            {
                let length = self.read(
                    usize::from(window.base),
                    &kinds::register(state, window.base)?,
                );
                self.ranged_holes(pc, length).map(Held::Pointer)
            }
            // `new Array()` and `new Object()`: the literals `[]` and `{}` of this site (`heap::construct`).
            Intrinsic::Array => self.holes(pc).map(Held::Pointer),
            Intrinsic::Object => Ok(Held::Pointer(self.object_at(pc)?)),
            intrinsic => Ok(Held::Pointer(self.failure(pc, state, intrinsic, window)?)),
        }
    }

    /// The fields its prototype holds `null` for start as `null` (`heap::Facts::defaults`).
    fn write_defaults(&mut self, object: ir::Value, body: u32) -> Result<(), String> {
        let bodies = &self.module.analysis.bodies;
        let facts = &self.module.analysis.facts;
        let defaults = facts
            .defaults
            .get(bodies.origin(body))
            .into_iter()
            .flatten()
            .filter_map(|atom| facts.field(body, *atom))
            .map(|(index, kind)| (self.module.analysis.field_offset(body, index), kind.clone()))
            .collect::<Vec<_>>();
        for (offset, kind) in defaults {
            let null = code::constant(self.b, self.module.pointer, 0);
            let place = object_emit::place(offset, &kind)?;
            quench_layers::engine::closed::field_write(self.b, object, place, null);
        }
        Ok(())
    }
}
