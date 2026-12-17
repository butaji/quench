//! Apply a pure conversion to known inputs. A dynamic input can retain
//! only the grammar when the consumer observes conversion success.
use crate::typed_ir::Lattice;
use super::{Abstract, Effect, Slot, Type, ValueType};
use crate::staged::abstract_frame::{AbstractFrame, LiteralChoice, constant_word};
use quench_facts::ids::TextId;
use crate::staged::{Constant, Invocation, call_native};
use crate::{ResidualProgram, Value};

/// Rebox only an exact numeric word, using its proven representation.
/// An int32 carries the low bits, while -0 must keep its binary64 sign.
pub(in crate::staged) fn exact_number(slot: Slot) -> Option<Value> {
    let bits = slot.value.word.as_constant()?;
    if slot.ty.is_int32() {
        return Some(Value::number(f64::from(bits as i32)));
    }
    (slot.ty == Type::NUMBER).then(|| Value::number(f64::from_bits(bits)))
}

/// Keep the call for coercion, dynamic values and wide results. Never
/// convert a wide integer into a float to fit an immediate.
pub(in crate::staged) fn unary(
    op: crate::staged::host_rows::ExactUnary,
    callee: Slot,
    args: &[Slot],
    site: &Invocation,
    program: &ResidualProgram,
    stage: &mut Abstract,
    frame: &mut AbstractFrame,
) -> Option<(Effect, Slot)> {
    use crate::staged::host_rows::{ExactUnary, ParsedNumber};
    let arg = *args.first()?;
    if arg.ty == Type::NEVER || !arg.ty.is_subtype(Type::NUMBER) {
        return None;
    }
    let number = match arg.ty.int_range() {
        Some(r) if r.min == r.max => Some(ParsedNumber::Int(r.min)),
        None if arg.ty == Type::NUMBER => arg.value.word.as_constant()
            .map(|bits| ParsedNumber::Float(f64::from_bits(bits))),
        _ => None,
    };
    if let Some(value) = number.and_then(|n| op.apply(n).immediate()) {
        return Some(constant(value));
    }
    let (effect, mut result) = if op == ExactUnary::Sqrt && args.len() == 1 {
        let call = call_native::MathCall::Unary(crate::staged::math::FloatUnary::Sqrt);
        residual_math(stage, frame, call, args, site, program)?
    } else {
        (Effect::Callee(callee), Slot::of_type(Type::NUMBER))
    };
    // The result subtype holds on every normal return, independent of how the
    // call is realized. Floor and ceil can return integers even for float inputs.
    let float = match op {
        ExactUnary::Sin | ExactUnary::Cos | ExactUnary::Sqrt => true,
        ExactUnary::Abs => arg.guest_float(),
        ExactUnary::Floor | ExactUnary::Ceil => false,
    };
    if float {
        result.value = result.value.as_guest_float();
    }
    Some((effect, result))
}

fn folded_math(call: call_native::MathCall, args: &[Slot]) -> Option<(Effect, Slot)> {
    let apply = |values: &[Value]| call_native::concrete_math_call(call, values).map(constant);
    match *args {
        [] => apply(&[]),
        [a] => apply(&[exact_number(a)?]),
        [a, b] => apply(&[exact_number(a)?, exact_number(b)?]),
        _ => None,
    }
}

impl Abstract {
    /// Once lookup proves a single numeric native, its concrete and residual
    /// projections take the same row. Coercion may invoke user code.
    pub(in crate::staged) fn numeric_native_result(
        &mut self,
        frame: &mut AbstractFrame,
        callee: Slot,
        site: &Invocation,
        args: &[Slot],
        program: &ResidualProgram,
    ) -> Option<(Effect, Slot)> {
        if callee.ty != Type::language(ValueType::Function)
            || !matches!(site.callee, crate::staged::Callee::Register(_))
        {
            return None;
        }
        let &[id] = self.sites(callee.value) else { return None };
        let super::Position::Native(native) = self.sites[id as usize].0 else { return None };
        if native == crate::heap::Native::ParseInt {
            // Only primitive text and an exact numeric radix need no
            // guest coercion. Keep parseInt prefix and signed-zero rules.
            let text = args.first()?;
            if text.ty != Type::language(ValueType::String) {
                return None;
            }
            let radix = match args.get(1) {
                None => 0,
                Some(base) if base.ty == Type::UNDEFINED => 0,
                Some(base) => crate::value::number_to_i32(exact_number(*base)?.immediate_number()?),
            };
            let source = site.arguments.registers(&program.method_arguments).next()?;
            return self.folded_parse(text, source, |s| {
                Some(Value::number(crate::vm::string_extra::parse_integer(s, radix)))
            });
        }
        let call = crate::vm::number::math_call(native)?;
        if let Some(folded) = folded_math(call, args) {
            return Some(folded);
        }
        residual_math(self, frame, call, args, site, program)
    }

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
            && let Some(result) = self.folded_parse(arg, source, |text| parse_literal(parser, text))
        {
            return Some(result);
        }
        Some(dynamic(callee, source, parser))
    }

    /// The String `arg` holds, parsed at solve time: folded where its literals are known, to the result it names.
    fn folded_parse(
        &mut self,
        arg: &Slot,
        source: crate::bytecode::Register,
        parse_text: impl Fn(&str) -> Option<Value>,
    ) -> Option<(Effect, Slot)> {
        let indices = self.string_indices(&arg.value)?;
        let parse = |index| self.objects.text_of(index).and_then(&parse_text);
        let fold = fold_literals(indices, parse)?;
        self.literal_result(source, fold)
    }

    fn literal_result(&mut self, source: crate::bytecode::Register, fold: Fold) -> Option<(Effect, Slot)> {
        match fold {
            Fold::Choice(literal, results) => {
                let [a, b] = results.map(immediate);
                let slot = a.join(self, b);
                let held = slot.number_held()?;
                let choice = LiteralChoice { source, literal, results, held };
                Some((Effect::Choice(choice), slot))
            }
            Fold::Constant(n) => Some(constant(n)),
        }
    }
}

enum Fold {
    Constant(Value),
    Choice(TextId, [Value; 2]),
}

fn dynamic(
    callee: Slot,
    source: crate::bytecode::Register,
    parser: &crate::staged::host_rows::NumberParser,
) -> (Effect, Slot) {
    let ty = Type::NUMBER.join(Type::UNDEFINED);
    use crate::staged::host_rows::NumberParser;
    let effect = match parser {
        NumberParser::Staged(grammar) => Effect::ParseNumber { source, grammar },
        NumberParser::Literal(_) => Effect::Callee(callee),
    };
    (effect, Slot::of_type(ty))
}

fn parse_literal(parser: &crate::staged::host_rows::NumberParser, text: &str) -> Option<Value> {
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
    indices: &[TextId],
    parse: impl Fn(TextId) -> Option<Value>,
) -> Option<Fold> {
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
        return Some(Fold::Constant(a));
    };
    let (literal, results) = match (repeated, many) {
        (true, true) => return None,
        (true, false) => (second, [b, a]),
        _ => (first, [a, b]),
    };
    Some(Fold::Choice(literal, results))
}

/// Coercion is unobservable only for numeric arguments. The shared
/// operation decides which of these calls it can perform directly.
fn residual_math(
    stage: &mut Abstract,
    frame: &mut AbstractFrame,
    call: call_native::MathCall,
    args: &[Slot],
    site: &Invocation,
    program: &ResidualProgram,
) -> Option<(Effect, Slot)> {
    let numeric = |arg: &Slot| arg.ty != Type::NEVER && arg.ty.is_subtype(Type::NUMBER);
    match args {
        [a] if numeric(a) => {}
        [a, b] if numeric(a) && numeric(b) => {}
        _ => return None,
    }
    let mut registers = site.arguments.registers(&program.method_arguments);
    let first = registers.next()?;
    let second = registers.next();
    let (value, ty) = call_native::math_from_frame(stage, frame, call, first, second)?;
    Some((Effect::Math { call, first, second }, Slot { value, ty }))
}
