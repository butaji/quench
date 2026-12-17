//! A failed search with a fresh RegExp leaves both the subject and the
//! legacy match state unchanged. A successful match may update that state.
use super::*;
use crate::heap::Native;
use crate::staged::abstract_program::text_literal;
use crate::staged::{Callee, Invocation};
use crate::vm::native_rows::Holder;
use quench_regexp::{RegExpFlags, Regex};

impl Abstract {
    pub(in crate::staged) fn replace_miss(
        &mut self,
        set: &ProgramSet<'_>,
        call: &Invocation,
        callee: Slot,
        receiver: Slot,
        args: &[Slot],
    ) -> Option<(Effect, Slot)> {
        let [pattern, replacement] = args else {
            return None;
        };
        let &[function] = self.sites(callee.value) else {
            return None;
        };
        if self.sites[function as usize].0 != Position::Native(Native::StringReplace)
            || callee.ty != Type::language(ValueType::Function)
            || !self.closed()
            || self.escaped()
        {
            return None;
        }
        let subject = text_literal(self, &receiver)?;
        let input = set.text_of(subject)?;
        text_literal(self, replacement)?;
        let &[object] = self.sites(pattern.value) else {
            return None;
        };
        let (
            Position::Allocation(owner, _),
            Allocation::RegExp {
                site,
                callee: Some(method),
            },
        ) = self.sites[object as usize]
        else {
            return None;
        };
        if !matches!(call.callee, Callee::Register(r) if r == method)
            || !input.is_ascii()
            || !self.pristine(object)
        {
            return None;
        }
        for holder in [Holder::StringPrototype, Holder::ObjectPrototype] {
            let id = self.holder_site(holder);
            if !self.pristine(id) {
                return None;
            }
        }
        let (program, _) = set.function(owner);
        let literal = program.regexp_literal_sites.get(site as usize)?;
        let text = |index: u32| match program.constants.get(index as usize)? {
            crate::bytecode::Constant::String(s) => Some(s.as_ref()),
            _ => None,
        };
        let source = text(literal.pattern_constant)?;
        let flags = RegExpFlags::parse(text(literal.flags_constant)?).ok()?;
        // No stateful flags or variable repetition during specialization.
        if flags.0 != 0
            || !source.is_ascii()
            || source.contains(['(', '[', '*', '+', '?', '{', '|'])
        {
            return None;
        }
        let matcher = Regex::with_flags(source, flags).ok()?;
        matcher
            .find_range_ascii(input.as_bytes(), 0, false)?
            .is_none()
            .then_some((Effect::Literal(subject), receiver))
    }
}

impl Abstract {
    /// A failed anchored substitution returns its receiver and zero.
    /// Retain the normal result window until all extra reads are solved.
    pub(in crate::staged) fn gsub_miss(
        &self,
        set: &ProgramSet<'_>,
        program: &crate::ResidualProgram,
        call: &Invocation,
        args: &[Slot],
    ) -> Option<(Effect, Slot)> {
        use crate::staged::abstract_flow::Extra;
        use crate::staged::abstract_frame::WindowValue;
        let [input, pattern, replacement] = args else {
            return None;
        };
        let subject = set.text_of(text_literal(self, input)?)?;
        let pattern = set.text_of(text_literal(self, pattern)?)?;
        text_literal(self, replacement)?;
        if !self.closed()
            || self.escaped()
            || !subject.is_ascii()
            || !pattern.is_ascii()
            || !crate::string_patterns::string_pattern::anchored_miss(
                subject.as_bytes(),
                pattern.as_bytes(),
            )
        {
            return None;
        }
        let primary = call.arguments.registers(&program.method_arguments).next()?;
        let second = WindowValue::Known(Extra::Integer(0));
        Some((Effect::ReturnWindow { primary, second }, *input))
    }
}
