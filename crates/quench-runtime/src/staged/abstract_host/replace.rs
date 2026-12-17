//! A failed search with a fresh RegExp leaves both the subject and the
//! legacy match state unchanged. A successful match may update that state.
use super::*;
use crate::staged::abstract_flow::Extra;
use crate::staged::abstract_frame::WindowValue;
use crate::heap::Native;
use crate::staged::abstract_program::text_literal;
use crate::staged::{Callee, Invocation};
use crate::vm::native_rows::Holder;
use quench_regexp::{RegExpFlags, Regex};

/// Only an empty replacement of a prefix can reuse an interned suffix.
/// The matchers supply byte offsets on the shared ASCII domain.
fn deleted_prefix(
    set: &ProgramSet<'_>,
    subject: &str,
    end: usize,
    replacement: TextId,
) -> Option<Extra> {
    if replacement != set.empty_text() {
        return None;
    }
    set.find_text(subject.get(end..)?).map(Extra::Text)
}

impl Abstract {
    pub(in crate::staged) fn literal_replace(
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
        let replacement = text_literal(self, replacement)?;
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
        let Some(range) = matcher.find_range_ascii(input.as_bytes(), 0, false)? else {
            return Some((Effect::Literal(subject), receiver));
        };
        // Only a sealed realm can discard the implicit write to RegExp.
        // Escape invalidates the whole solve, unknown property reads wake
        // just the consumers of this fact.
        self.watch(Location::RegExpState);
        if range.start != 0
            || self.host_names.is_none()
            || self.bare.is_some()
            || set.programs().count() != 1
            || self.objects.regexp_observed
        {
            return None;
        }
        let result = deleted_prefix(set, input, range.end, replacement)?;
        let (effect, constant) = result.constant();
        let (value, ty) = crate::staged::abstract_frame::constant_word(constant);
        Some((effect, Slot { value, ty }))
    }

    /// Keep the primary and the substitution count together until every
    /// result observer has been solved.
    pub(in crate::staged) fn literal_gsub(
        &self,
        set: &ProgramSet<'_>,
        program: &crate::ResidualProgram,
        call: &Invocation,
        args: &[Slot],
    ) -> Option<(Effect, Slot)> {
        let [input, pattern, replacement] = args else {
            return None;
        };
        let subject = set.text_of(text_literal(self, input)?)?;
        let pattern = set.text_of(text_literal(self, pattern)?)?;
        let replacement = text_literal(self, replacement)?;
        if !self.closed() || self.escaped() || !subject.is_ascii() || !pattern.is_ascii() {
            return None;
        }
        let matched = crate::string_patterns::string_pattern::anchored_end(
            subject.as_bytes(),
            pattern.as_bytes(),
        )?;
        let (primary, result) = match matched {
            None => {
                let source = call.arguments.registers(&program.method_arguments).next()?;
                (WindowValue::Register(source), *input)
            }
            Some(end) => {
                let extra = deleted_prefix(set, subject, end, replacement)?;
                let (value, ty) = crate::staged::abstract_frame::constant_word(extra.constant().1);
                (WindowValue::Known(extra), Slot { value, ty })
            }
        };
        let second = WindowValue::Known(Extra::Integer(i32::from(matched.is_some())));
        Some((Effect::ReturnWindow { primary, second }, result))
    }
}
