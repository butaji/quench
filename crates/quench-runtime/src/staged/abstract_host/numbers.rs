//! Apply a pure conversion to known inputs. A dynamic input can retain
//! only the grammar when the consumer observes conversion success.
use super::{Abstract, Effect, Slot, Type, ValueType};
use crate::staged::abstract_frame::{LiteralChoice, constant_word};
use crate::staged::{Constant, Invocation};
use crate::{ResidualProgram, Value};

impl Abstract {
    #[cold]
    pub(in crate::staged) fn parsed_number(
        &mut self,
        (callee, parser): (Slot, &crate::staged::host_rows::NumberParser),
        site: &Invocation,
        args: &[Slot],
        program: &ResidualProgram,
    ) -> Option<(Effect, Slot)> {
        let arg = parser.default_argument(args, |base| {
            base.ty != Type::NEVER && base.ty.is_subtype(Type::NULLISH)
        })?;
        let source = site.arguments.registers(&program.method_arguments).next()?;
        if arg.ty == Type::NEVER {
            return None;
        }
        if arg.ty.is_subtype(Type::NUMBER) {
            return Some((Effect::Alias(source), *arg));
        }
        if arg.ty.is_subtype(Type::NULLISH) {
            return Some(constant(Value::UNDEFINED));
        }
        let text = Type::language(ValueType::String);
        if !arg.ty.is_subtype(text.join(Type::NULLISH)) {
            return None;
        }
        if arg.ty == text
            && let Some(indices) = self.string_indices(&arg.value)
        {
            let parse = |index| parse_literal(program, parser, index);
            if let Some(effect) = fold_literals(indices, source, parse) {
                return self.literal_result(effect);
            }
        }
        Some(dynamic(callee, source, parser))
    }

    fn literal_result(&mut self, effect: Effect) -> Option<(Effect, Slot)> {
        match effect {
            Effect::Choice(choice) => {
                let [a, b] = choice.results.map(immediate);
                Some((effect, a.join(self, b)))
            }
            Effect::Constant(n) => Some(constant(n)),
            _ => None,
        }
    }
}

fn dynamic(
    callee: Slot,
    source: crate::bytecode::Register,
    parser: &crate::staged::host_rows::NumberParser,
) -> (Effect, Slot) {
    let ty = Type::NUMBER.join(Type::UNDEFINED);
    let effect = match parser.grammar {
        Some(grammar) => Effect::Recognize { source, grammar, callee },
        None => Effect::Callee(callee),
    };
    (effect, Slot::of_type(ty))
}

fn parse_literal(
    program: &ResidualProgram,
    parser: &crate::staged::host_rows::NumberParser,
    index: u32,
) -> Option<Value> {
    let crate::bytecode::Constant::String(text) = program.constants.get(index as usize)? else {
        return None;
    };
    parser.immediate(text.is_ascii().then_some(text)?)
}

fn constant(value: Value) -> (Effect, Slot) {
    (Effect::Constant(value), immediate(value))
}

fn immediate(value: Value) -> Slot {
    let (value, ty) = constant_word(Constant::untyped(value));
    Slot { value, ty }
}

/// One comparison suffices if a single spelling differs from the rest.
/// Compare the result bits to preserve signed zero and subtype distinctions.
#[cold]
fn fold_literals(
    indices: &[u32],
    source: crate::bytecode::Register,
    parse: impl Fn(u32) -> Option<Value>,
) -> Option<Effect> {
    let (&first, rest) = indices.split_first()?;
    let a = parse(first)?;
    let mut other = None;
    let mut repeated = false;
    for &index in rest {
        let b = parse(index)?;
        if a.to_bits() == b.to_bits() {
            repeated = true;
            continue;
        }
        match other {
            None => other = Some((index, b, false)),
            Some((_, value, _)) if value.to_bits() == b.to_bits() => other = Some((index, b, true)),
            _ => return None,
        }
    }
    let Some((second, b, many)) = other else {
        return Some(Effect::Constant(a));
    };
    let (literal, results) = match (repeated, many) {
        (true, true) => return None,
        (true, false) => (second, [b, a]),
        _ => (first, [a, b]),
    };
    numeric_choice(source, literal, results)
}

/// Both arms must materialize in the same machine lane.
fn numeric_choice(
    source: crate::bytecode::Register,
    literal: u32,
    results: [Value; 2],
) -> Option<Effect> {
    let [a, b] = results;
    a.as_number()?;
    b.as_number()?;
    if a.number_int32().is_some() != b.number_int32().is_some() {
        return None;
    }
    Some(Effect::Choice(LiteralChoice {
        source,
        literal,
        results,
    }))
}
