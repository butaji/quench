use crate::bytecode::Emit;
use super::*;
use crate::bytecode::{
    CALL_INVOKE, JUMP_IF_FALSE, REGISTER_MOVE, SLOPPY_ELEMENT_STORE, Traits,
    the_op,
};

/// The op that reads a template site cache.
const TEMPLATE_CACHE_LOAD: Op = the_op(Traits::TEMPLATE_CACHE_LOAD);
/// The op that fills a template site cache.
const TEMPLATE_CACHE_STORE: Op = the_op(Traits::TEMPLATE_CACHE_STORE);
/// The op that builds an array from a register window.
const ARRAY_MAKE: Op = the_op(Traits::ARRAY_MAKE);
/// The op that allocates a plain object.
const OBJECT_MAKE: Op = the_op(Traits::OBJECT_MAKE);
/// The op that loads a constant.
const CONSTANT_LOAD: Op = the_op(Traits::CONSTANT_LOAD);
/// The op that applies a unary operator to a register.
const UNARY_OP: Op = the_op(Traits::RETURNING_UNARY);
/// The op that joins a window of string parts.
const STRING_CONCAT: Op = the_op(Traits::STRING_CONCAT);

impl FunctionCompiler<'_, '_> {
    pub(super) fn tagged_template(
        &mut self,
        value: &oxc_ast::ast::TaggedTemplateExpression<'_>,
    ) -> Register {
        let (tag, this) = self.callee(&value.tag);
        let strings = self.reg();
        let site = self.owner.template_site();
        self.emit(
            TEMPLATE_CACHE_LOAD,
            strings,
            Register::from_raw(0),
            Register::from_raw(0),
            site,
        );
        let undefined = self.literal(Constant::Undefined);
        let missing = self.emit_binary(
            BinaryOperator::StrictEquality as u32,
            Operand::register(strings),
            Operand::register(undefined),
        );
        let cached_template = self.emit(
            JUMP_IF_FALSE,
            missing,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.make_template_object(value, strings);
        self.emit(
            TEMPLATE_CACHE_STORE,
            strings,
            Register::from_raw(0),
            Register::from_raw(0),
            site,
        );
        self.patch(cached_template);
        self.call_tagged_template(value, tag, this, strings)
    }

    /// Builds the template object of a tagged template into `strings`: its cooked and raw arrays,
    /// filled from the quasis and frozen.
    fn make_template_object(&mut self, value: &oxc_ast::ast::TaggedTemplateExpression<'_>, strings: Register) {
        let quasis = value.quasi.quasis.len() as u32;
        self.emit(ARRAY_MAKE, strings, Register::from_raw(0), Register::from_raw(0), quasis);
        let raw_strings = self.reg();
        self.emit(ARRAY_MAKE, raw_strings, Register::from_raw(0), Register::from_raw(0), quasis);
        self.store_template_strings(value, strings, raw_strings);
        self.freeze_template_strings(strings, raw_strings);
    }

    /// Stores each quasi's cooked and raw text at its index in the template's two arrays.
    fn store_template_strings(
        &mut self,
        value: &oxc_ast::ast::TaggedTemplateExpression<'_>,
        strings: Register,
        raw_strings: Register,
    ) {
        for (index, quasi) in value.quasi.quasis.iter().enumerate() {
            let key = self.literal(Constant::Number(index as f64));
            let string = quasi
                .value
                .cooked
                .as_ref()
                .map(|cooked| self.literal(Constant::String(cooked.as_str().into())))
                .unwrap_or_else(|| self.literal(Constant::Undefined));
            self.emit(SLOPPY_ELEMENT_STORE, string, strings, key, 0);
            let raw = self.literal(Constant::String(quasi.value.raw.as_str().into()));
            self.emit(SLOPPY_ELEMENT_STORE, raw, raw_strings, key, 0);
        }
    }

    /// Defines the template's `raw` property as a non-writable, non-enumerable, non-configurable
    /// descriptor, then freezes both arrays.
    fn freeze_template_strings(&mut self, strings: Register, raw_strings: Register) {
        let descriptor = self.reg();
        self.emit(
            OBJECT_MAKE,
            descriptor,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.set_template_descriptor_field(descriptor, "value", raw_strings);
        for field in ["writable", "enumerable", "configurable"] {
            let value = self.literal(Constant::Boolean(false));
            self.set_template_descriptor_field(descriptor, field, value);
        }
        let raw_key = self.literal(Constant::String("raw".into()));
        self.call_template_intrinsic(
            "\0quench:object-define-property",
            &[strings, raw_key, descriptor],
        );
        self.call_template_intrinsic("\0quench:object-freeze", &[raw_strings]);
        self.call_template_intrinsic("\0quench:object-freeze", &[strings]);
    }

    /// Calls the tag with the template strings and each substitution, in a contiguous argument window.
    fn call_tagged_template(
        &mut self,
        value: &oxc_ast::ast::TaggedTemplateExpression<'_>,
        tag: Register,
        this: Register,
        strings: Register,
    ) -> Register {
        // Evaluate substitutions before reserving the contiguous call-argument
        // window. Each expression may allocate temporaries; reserving a slot
        // first would let those temporaries occupy the next argument register.
        let substitutions = value
            .quasi
            .expressions
            .iter()
            .map(|expression| self.expression(expression))
            .collect::<Vec<_>>();
        let base = self.regs.next_reg;
        self.copy_template_call_arguments(strings, &substitutions);
        let result = self.reg();
        self.emit(
            CALL_INVOKE,
            result,
            tag,
            this,
            crate::bytecode::ImmediateLayout::call_immediate(
                base,
                (1 + value.quasi.expressions.len()) as u16,
                false,
                false,
            ),
        );
        result
    }

    /// Copies the template object, then each substitution, into the call's argument window in order.
    fn copy_template_call_arguments(&mut self, strings: Register, substitutions: &[Register]) {
        let strings_arg = self.reg();
        self.emit(REGISTER_MOVE, strings_arg, strings, Register::from_raw(0), 0);
        for &value in substitutions {
            let argument = self.reg();
            self.emit(REGISTER_MOVE, argument, value, Register::from_raw(0), 0);
        }
    }

    /// `"text" + a + b ...`: every `+` has a string on its left, so the chain is one
    /// concatenation. Each dynamic operand is converted (`ToPrimitive` default, then
    /// `ToString`) right after it is evaluated, which is when the nested `+` would convert it,
    /// and `StringConcat` joins the parts once instead of building every intermediate string.
    pub(super) fn string_chain(&mut self, value: &BinaryExpression<'_>) -> Option<Register> {
        if self.pending.chain_miss == Some(value.span.start) {
            return None;
        }
        let (leading, rights) = match addition_chain(value) {
            Ok(chain) => chain,
            Err(miss) => {
                self.pending.chain_miss = miss.then_some(value.span.start);
                return None;
            }
        };
        let mut parts = vec![(None, Some(super::string::constant(leading)))];
        for part in rights {
            let text = self
                .static_value(part)
                .filter(|constant| matches!(constant, Constant::String(_)));
            parts.push((Some(part), text));
        }
        let dynamic = parts.iter().filter(|(_, text)| text.is_none()).count();
        if dynamic == 0 {
            // Every chain below it, starting here, has only some of these static parts.
            self.pending.chain_miss = Some(value.span.start);
        }
        (parts.len() >= CHAIN_MIN_PARTS && dynamic > 0).then(|| self.concat_parts(parts))
    }

    /// Joins `(operand, constant)` parts into one window; an operand without a constant is
    /// evaluated and converted as the right side of `+`.
    fn concat_parts(
        &mut self,
        parts: Vec<(Option<&Expression<'_>>, Option<Constant>)>,
    ) -> Register {
        let base = self.regs.next_reg;
        for _ in &parts {
            self.reg();
        }
        for (offset, part) in parts.iter().enumerate() {
            self.load_concat_part(base.offset(offset as u16), part);
        }
        self.emit_string_concat(base, parts.len());
        base
    }

    /// Joins the `count` string parts from `base` on into `base` (`StringConcat`).
    fn emit_string_concat(&mut self, base: Register, count: usize) {
        self.emit(
            STRING_CONCAT,
            base,
            base,
            Register::from_raw(count as u16),
            0,
        );
    }

    /// Loads one part of a string concatenation into `slot`: a constant text, or an operand
    /// converted to a string.
    fn load_concat_part(
        &mut self,
        slot: Register,
        (operand, text): &(Option<&Expression<'_>>, Option<Constant>),
    ) {
        match (text, operand) {
            (Some(constant), _) => {
                let constant = self.owner.constant(constant.clone());
                self.emit(
                    CONSTANT_LOAD,
                    slot,
                    Register::from_raw(0),
                    Register::from_raw(0),
                    constant,
                );
            }
            (None, Some(operand)) => {
                let value = self.expression(operand);
                self.emit(
                    UNARY_OP,
                    slot,
                    value,
                    Register::from_raw(0),
                    crate::bytecode::UNARY_ADD_OPERAND_STRING,
                );
            }
            (None, None) => unreachable!("a part is a constant or an operand"),
        }
    }

    fn set_template_descriptor_field(&mut self, descriptor: Register, name: &str, value: Register) {
        let atom = self.owner.atom(name);
        let cache = self.owner.cache_site();
        Emit::emit_set_field(self, value, descriptor, cache, atom);
    }

    fn call_template_intrinsic(&mut self, name: &str, arguments: &[Register]) -> Register {
        let callee = self.load_name(name);
        let this = self.literal(Constant::Undefined);
        let base = self.regs.next_reg;
        for argument in arguments {
            let slot = self.reg();
            self.emit(REGISTER_MOVE, slot, *argument, Register::from_raw(0), 0);
        }
        let result = self.reg();
        self.emit(
            CALL_INVOKE,
            result,
            callee,
            this,
            crate::bytecode::ImmediateLayout::call_immediate(
                base,
                arguments.len() as u16,
                false,
                false,
            ),
        );
        result
    }

    pub(super) fn string_literal(&mut self, value: &oxc_ast::ast::StringLiteral<'_>) -> Register {
        self.literal(super::string::constant(value))
    }

    pub(super) fn bigint_literal(&mut self, value: &oxc_ast::ast::BigIntLiteral<'_>) -> Register {
        self.literal(Constant::BigInt(Box::new(crate::bigint::decimal_literal(
            &value.value,
        ))))
    }

    pub(super) fn template_literal(
        &mut self,
        template: &oxc_ast::ast::TemplateLiteral<'_>,
    ) -> Register {
        if let Some(invalid) = template
            .quasis
            .iter()
            .find(|quasi| quasi.value.cooked.is_none())
        {
            self.owner
                .reject(invalid.span, "invalid template escape sequence");
            return self.literal(Constant::Undefined);
        }
        let Some(last) = template.expressions.len().checked_sub(1) else {
            let text = template
                .quasis
                .first()
                .map(|quasi| super::string::template_constant(&quasi.value));
            return self.literal(text.unwrap_or_else(|| Constant::String("".into())));
        };
        // Every part becomes a string before the parts are joined, so an empty text adds
        // nothing (`"" + s` is `s`) and is left out of the window.
        let texts = template
            .quasis
            .iter()
            .map(|quasi| &quasi.value)
            .filter(|text| text.cooked.as_ref().is_some_and(|text| !text.is_empty()));
        let parts = texts.count() + template.expressions.len();
        let base = self.regs.next_reg;
        for _ in 0..parts {
            self.reg();
        }
        let slot = self.emit_template_parts(template, last, base);
        debug_assert_eq!(slot.index() - base.index(), parts);
        self.emit_string_concat(base, parts);
        base
    }

    /// Writes the template's parts into the registers from `slot` on, each text as a constant and
    /// each substitution converted to a string (the last one by `StringConcat`), and yields the
    /// register after the last part written.
    fn emit_template_parts(
        &mut self,
        template: &oxc_ast::ast::TemplateLiteral<'_>,
        last: usize,
        mut slot: Register,
    ) -> Register {
        for (index, text) in template.quasis.iter().map(|quasi| &quasi.value).enumerate() {
            if text.cooked.as_ref().is_some_and(|text| !text.is_empty()) {
                let constant = self.owner.constant(super::string::template_constant(text));
                self.emit(
                    CONSTANT_LOAD,
                    slot,
                    Register::from_raw(0),
                    Register::from_raw(0),
                    constant,
                );
                slot = slot.offset(1);
            }
            let Some(expression) = template.expressions.get(index) else {
                break;
            };
            self.emit_substitution_part(slot, expression, index == last);
            slot = slot.offset(1);
        }
        slot
    }

    /// Writes one substitution into `slot` as a string. The last one is left for `StringConcat`
    /// to convert itself: no evaluation follows it, so nothing can observe when its ToString runs.
    fn emit_substitution_part(&mut self, slot: Register, expression: &Expression<'_>, last: bool) {
        let value = self.expression(expression);
        if last {
            self.emit(REGISTER_MOVE, slot, value, Register::from_raw(0), 0);
        } else {
            self.emit(
                UNARY_OP,
                slot,
                value,
                Register::from_raw(0),
                crate::bytecode::UNARY_TO_STRING_PRIMITIVE,
            );
        }
    }
}

/// The leading literal plus two operands: the fewest parts for which one join beats nested `+`.
const CHAIN_MIN_PARTS: usize = 3;

/// The leading string literal and the right operands, in order, of a left-nested `+` chain
/// that starts with a string literal. Otherwise whether the chain was all `+` down to a
/// leftmost operand that is no string literal: then every chain below it, which starts at the
/// same place, misses too (`string_chain` remembers that, so a long chain is walked once).
fn addition_chain<'e, 'a>(
    value: &'e BinaryExpression<'a>,
) -> Result<(&'e oxc_ast::ast::StringLiteral<'a>, Vec<&'e Expression<'a>>), bool> {
    let mut rights = Vec::new();
    let mut head = value;
    loop {
        if head.operator != BinaryOperator::Addition {
            return Err(false);
        }
        rights.push(&head.right);
        match &head.left {
            Expression::BinaryExpression(inner) => head = inner,
            Expression::StringLiteral(text) => {
                rights.reverse();
                return Ok((text, rights));
            }
            _ => return Err(true),
        }
    }
}
