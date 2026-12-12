//! Comparisons and tests answered by a test of their operands' values rather than a row (`ops::tested_by_value`): an
//! equality of strings, an absence test, a boolean against a constant, an identity of dynamic words, an `instanceof`
//! whether a word addresses an object answers, and a `typeof` test of a dynamic word; each as a jump's branch or as
//! the boolean a value instruction defines.
use super::emit::{Emitter, Held};
use super::kinds::{self, RANK_OPTIONAL, Val};
use super::lower::Edge;
use super::ops;
use quench_layers::engine::closed;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{ImmediateRole, WideInstruction, typeof_test};
use quench_runtime::staged::machine::{Binary, Lane, MachineScalar, Relation};
use quench_runtime::staged::number_machine::number_relation;
use quench_runtime::staged::numeric::Domain;
use quench_runtime::staged::residual_word as word;
use quench_runtime::staged::meaning;
use quench_runtime::staged::sealed;
use quench_runtime::vm::operations::NumberRelation;

impl Emitter<'_, '_> {
    /// The test that answers a comparison by `operator` of `operands` (`ops::tested_by_value`), and the answer that
    /// holds where the comparison does; `None` where a row compares them.
    pub(super) fn value_test(
        &mut self,
        operator: u32,
        operands: ((Held, &Val), (Held, &Val)),
    ) -> Result<Option<(ir::Value, bool)>, String> {
        match self.primitive_test(operator, operands)? {
            Some(test) => Ok(Some(test)),
            None => self.object_test(operator, operands),
        }
    }

    /// The test of two values the build holds as strings, bytes or words of a number: an equality or order of strings,
    /// an absence test, or a boolean's equality.
    fn primitive_test(
        &mut self,
        operator: u32,
        ((left, left_kind), (right, right_kind)): ((Held, &Val), (Held, &Val)),
    ) -> Result<Option<(ir::Value, bool)>, String> {
        let affirms = ops::affirms_equality(operator);
        if ops::string_equality(operator, left_kind, right_kind) {
            let (left, right) = self.string_pair(left, left_kind, right, right_kind)?;
            let equal = self.edge_call(Edge::StringsEqual, &[left, right])[0];
            return Ok(Some((equal, affirms)));
        }
        if ops::string_order(operator, left_kind, right_kind) {
            let pair = self.string_pair(left, left_kind, right, right_kind)?;
            return self.string_order_test(operator, pair).map(Some);
        }
        if ops::absence_test(operator, left_kind, right_kind) {
            let present = match (left, right) {
                (Held::Number(word, RANK_OPTIONAL), _) | (_, Held::Number(word, RANK_OPTIONAL)) => {
                    code::optional_present(self.b, word)
                }
                (Held::Pointer(word), _) | (_, Held::Pointer(word)) => {
                    code::scalar_machine(self.b).raw_compare_imm(Relation::NotEqual, word, 0)
                }
                _ => return Err("an absence test of no word that may be absent".into()),
            };
            return Ok(Some((present, !affirms)));
        }
        if let Some(known) = ops::boolean_equality(operator, left_kind, right_kind) {
            let ((Held::Boolean(byte), _) | (_, Held::Boolean(byte))) = (left, right) else {
                return Err("a boolean held as no byte".into());
            };
            return Ok(Some((byte, known == affirms)));
        }
        Ok(None)
    }

    /// The test of two object-or-word operands: identity of words, a tag test, or a class test of an object.
    fn object_test(
        &mut self,
        operator: u32,
        ((left, left_kind), (right, right_kind)): ((Held, &Val), (Held, &Val)),
    ) -> Result<Option<(ir::Value, bool)>, String> {
        let affirms = ops::affirms_equality(operator);
        if let Some(identity) = super::dynamic::identity(operator, left_kind, right_kind) {
            let word = self.word_identical(identity, (left, left_kind), (right, right_kind))?;
            return Ok(Some((word, affirms)));
        }
        if let Some(tag) = ops::tag_test(self.context().facts, operator, left_kind, right_kind) {
            return Ok(Some((self.addresses(left, left_kind, tag)?, true)));
        }
        if let Some(classes) =
            super::instance::by_class(self.context().facts, operator, left_kind, right_kind)
        {
            return Ok(Some((self.of_classes(left, &classes)?, true)));
        }
        Ok(None)
    }

    /// The string values of a comparison's two operands, the left first.
    fn string_pair(
        &mut self,
        left: Held,
        left_kind: &Val,
        right: Held,
        right_kind: &Val,
    ) -> Result<(ir::Value, ir::Value), String> {
        let left = super::print::string(self, left, left_kind)?;
        let right = super::print::string(self, right, right_kind)?;
        Ok((left, right))
    }

    /// Whether the string order of `(left, right)` relates to 0 as `operator` relates it: the edge row's order.
    fn string_order_test(
        &mut self,
        operator: u32,
        (left, right): (ir::Value, ir::Value),
    ) -> Result<(ir::Value, bool), String> {
        let order = self.edge_call(Edge::StringsOrder, &[left, right])[0];
        let zero = code::constant(self.b, ir::types::I32, 0);
        let relation = NumberRelation::from_operator(operator)
            .ok_or("a string relation of no relational operator")?;
        let machine = code::scalar_machine(self.b);
        Ok((
            number_relation(machine, relation, order, zero, Domain::Int32),
            true,
        ))
    }

    /// A value instruction at `pc` a value test answers: a `typeof` test of a dynamic word, or a comparison
    /// (`compared`), its boolean defined (or returned). Whether the instruction was one.
    pub(super) fn tested(
        &mut self,
        pc: usize,
        state: &[Val],
        (instruction, returning): (WideInstruction, bool),
    ) -> Result<bool, String> {
        if meaning::is_jump_binary_false(instruction) {
            return self.tested_jump(pc, state, instruction);
        }
        let held = match self.typeof_tested(state, instruction)? {
            Some(held) => Some(held),
            None => self.compared(state, instruction)?,
        };
        let Some(held) = held else {
            return Ok(false);
        };
        let result = usize::from(instruction.result_register());
        let after = self.after(pc)?;
        if returning {
            return self.ret(held, &after[result]).map(|()| true);
        }
        self.write(result, &after[result], held);
        self.jump(pc, pc + 1).map(|()| true)
    }

    /// `typeof x === name` (or `!==`) of a dynamic word `x`: its tag's answer, a boolean byte.
    fn typeof_tested(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<Held>, String> {
        let tested = (instruction.op().immediate_role() == ImmediateRole::UnaryOperator)
            .then(|| typeof_test(instruction.unary_operator()))
            .flatten();
        let Some((name, negated)) = tested else {
            return Ok(None);
        };
        let kind = kinds::register(state, instruction.register_b())?;
        if !matches!(kind, Val::Dynamic(..)) {
            return Ok(None);
        }
        let Held::Pointer(boxed) = self.read(usize::from(instruction.register_b()), &kind) else {
            return Err("a dynamic word held as no word".into());
        };
        let machine = code::scalar_machine(self.b);
        let is = word::typeof_is(machine, boxed, name, code::UNDEFINED_WORD);
        Ok(Some(Held::Boolean(machine.raw_binary_imm(
            Binary::Xor,
            is,
            i64::from(negated),
        ))))
    }

    /// A comparison jump a value test answers: to its target where the comparison is false.
    fn tested_jump(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<bool, String> {
        let operator = instruction.binary_operator_field();
        let Some(Held::Boolean(holds)) = self.comparison_test(state, instruction, operator)? else {
            return Ok(false);
        };
        let fails = code::scalar_machine(self.b).raw_binary_imm(Binary::Xor, holds, 1);
        self.flow(pc, state, instruction, closed::Flow::Branch(fails)).map(|()| true)
    }

    /// A binary operator's boolean a value test answers, or a comparison the kinds decide (`Held::Known`).
    fn compared(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<Held>, String> {
        if instruction.op().immediate_role() != ImmediateRole::BinaryOperator {
            return Ok(None);
        }
        self.comparison_test(state, instruction, instruction.binary_operator())
    }

    /// The boolean of a comparison by `operator` of `instruction`'s operands a value test answers, or one the kinds
    /// decide (`Held::Known`).
    fn comparison_test(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
        operator: u32,
    ) -> Result<Option<Held>, String> {
        let cx = self.context();
        let left_kind = kinds::operand(&cx, state, instruction.operand_b())?;
        let right_kind = kinds::operand(&cx, state, instruction.operand_c())?;
        if ops::decided(cx.facts, operator, &left_kind, &right_kind).is_some() {
            return Ok(Some(Held::Known));
        }
        if !ops::tested_by_value(cx.facts, operator, &left_kind, &right_kind) {
            return Ok(None);
        }
        let (left, left_kind) = self.operand(state, instruction.operand_b())?;
        let (right, right_kind) = self.operand(state, instruction.operand_c())?;
        let (asked, answer) = self
            .value_test(operator, ((left, &left_kind), (right, &right_kind)))?
            .ok_or("a value test that tests nothing")?;
        let machine = code::scalar_machine(self.b);
        let set = machine.raw_compare_imm(Relation::NotEqual, asked, 0);
        Ok(Some(Held::Boolean(machine.raw_binary_imm(
            Binary::Xor,
            set,
            i64::from(!answer),
        ))))
    }

    /// Whether the object `held` (of a union, never absent) is of one of `classes`, by its class word.
    fn of_classes(&mut self, held: Held, classes: &[u32]) -> Result<ir::Value, String> {
        let Held::Pointer(object) = held else {
            return Err("a union in no pointer".into());
        };
        let class = closed::field_read(self.b, object, sealed::Place::word(0, sealed::Held::Word));
        let machine = code::scalar_machine(self.b);
        let none = machine.raw_const(Lane::I8, 0);
        Ok(classes.iter().fold(none, |any, member| {
            let is = machine.raw_compare_imm(Relation::Equal, class, i64::from(*member));
            machine.raw_binary(Binary::Or, any, is)
        }))
    }
}
