//! The code of dynamic words (`dynamic`): a value boxed where its kind joins into one, and a word's tag read where a
//! use needs one kind, by the rows of `staged::residual_word`.
use super::dynamic::Identity;
use super::emit::{Emitter, Held};
use super::kinds::{RANK_NUMBER, RANK_OPTIONAL, Val};
use super::lower::Edge;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::WideInstruction;
use quench_runtime::staged::residual_rules as rules;
use quench_runtime::staged::residual_word as word;

impl Emitter<'_, '_> {
    /// `held`, a value of the boxable kind `have` (`dynamic::boxable`), as a dynamic word holds it.
    pub(super) fn boxed(&mut self, held: Held, have: &Val) -> Result<ir::Value, String> {
        let pointer = self.module.pointer;
        Ok(match (have, held) {
            (Val::Dynamic(..), Held::Pointer(boxed)) => boxed,
            (Val::Null, _) => code::constant(self.b, pointer, word::NULL_WORD),
            (Val::Undefined, _) => code::constant(self.b, pointer, code::UNDEFINED_WORD),
            (Val::Bool(value), _) => {
                code::constant(self.b, pointer, word::FALSE_WORD + i64::from(*value))
            }
            (Val::Frozen(at), _) => {
                let number = super::ops::FROZEN_NUMBERS[usize::from(*at)].1;
                code::constant(self.b, pointer, word::number_word(number))
            }
            (Val::Optional(..), Held::Number(word, RANK_OPTIONAL)) => self.boxed_optional(word),
            (Val::Boolean, Held::Boolean(byte)) => {
                word::boxed_boolean(code::scalar_machine(self.b), byte)
            }
            (kind, Held::Number(value, rank)) if kind.rank().is_some() => {
                let number = self.widen(value, rank, RANK_NUMBER);
                word::boxed_number(code::scalar_machine(self.b), number)
            }
            (kind, held) => self.boxed_address(held, kind)?,
        })
    }

    /// `held`, a value of a boxable kind held by its address (a string, an array, an object), as a dynamic word holds
    /// it: the address tagged by its kind (`dynamic::tag`).
    fn boxed_address(&mut self, held: Held, have: &Val) -> Result<ir::Value, String> {
        Ok(match (have, held) {
            (Val::NullishStr, Held::Pointer(string)) => {
                word::boxed_nullable(code::scalar_machine(self.b), string, word::STRING_TAG)
            }
            (kind, held) if kind.string() => {
                let string = super::print::string(self, held, kind)?;
                code::offset(self.b, string, word::STRING_TAG)
            }
            (kind, Held::Pointer(address))
                if kind.is_array() || !super::dynamic::classes(kind).is_empty() =>
            {
                code::offset(self.b, address, super::dynamic::tag(kind))
            }
            (kind, _) => return Err(format!("{kind:?} boxes into no dynamic word")),
        })
    }

    /// The int32-or-absent `word` (`Val::Optional`) as a dynamic word holds it: its int32's Number, `undefined`'s word
    /// for `closed_code::ABSENT_INT32`, `null`'s for `closed_code::NULL_INT32`.
    fn boxed_optional(&mut self, optional: ir::Value) -> ir::Value {
        let present = code::optional_present(self.b, optional);
        rules::boxed_optional(
            code::scalar_machine(self.b),
            optional,
            present,
            code::NULL_INT32,
            code::UNDEFINED_WORD,
        )
    }

    /// The value in `slot`, of the boxable kind `have`, as a dynamic word holds it.
    pub(super) fn boxed_slot(&mut self, slot: usize, have: &Val) -> Result<ir::Value, String> {
        let held = self.read(slot, have);
        self.boxed(held, have)
    }

    /// Whether two values, a dynamic word and a value of another boxable kind (`dynamic::identity`), are strictly
    /// equal.
    pub(super) fn word_identical(
        &mut self,
        identity: Identity,
        (left, left_kind): (Held, &Val),
        (right, right_kind): (Held, &Val),
    ) -> Result<ir::Value, String> {
        let (boxed, (other, other_kind)) = match left_kind {
            Val::Dynamic(..) => (left, (right, right_kind)),
            _ => (right, (left, left_kind)),
        };
        let Held::Pointer(boxed) = boxed else {
            return Err("a dynamic word held as no word".into());
        };
        match identity {
            Identity::Words => {
                let Held::Pointer(other) = other else {
                    return Err("a dynamic word held as no word".into());
                };
                Ok(self.words_identical(boxed, other))
            }
            Identity::Word => {
                let other = self.boxed(other, other_kind)?;
                Ok(word::same(code::scalar_machine(self.b), boxed, other))
            }
            Identity::Number => self.number_identical(boxed, other, other_kind),
            Identity::String => self.string_identical(boxed, other, other_kind),
        }
    }

    /// Whether the dynamic word `boxed` holds a Number equal to `other`, a value of kind `other_kind` that must be a
    /// Number (`Identity::Number`).
    fn number_identical(
        &mut self,
        boxed: ir::Value,
        other: Held,
        other_kind: &Val,
    ) -> Result<ir::Value, String> {
        let Held::Number(value, rank) = other else {
            return Err(format!("{other_kind:?} held as no Number"));
        };
        let number = self.widen(value, rank, RANK_NUMBER);
        Ok(word::number_equal(
            code::scalar_machine(self.b),
            boxed,
            number,
        ))
    }

    /// Whether the dynamic word `boxed` holds a string equal to `other`, a value of kind `other_kind` that must be a
    /// string (`Identity::String`): a string word whose units the edge compares.
    fn string_identical(
        &mut self,
        boxed: ir::Value,
        other: Held,
        other_kind: &Val,
    ) -> Result<ir::Value, String> {
        let string = super::print::string(self, other, other_kind)?;
        let (is, compared) = rules::string_units(code::scalar_machine(self.b), boxed, string);
        let equal = self.edge_call(Edge::StringsEqual, &[compared, string])[0];
        Ok(rules::string_equal(code::scalar_machine(self.b), is, equal))
    }

    /// Whether two dynamic words hold strictly equal values: equal words are (but NaN's), two Numbers are where their
    /// binary64s are, and two strings of other words where their units are, which only they call the edge to compare.
    fn words_identical(&mut self, left: ir::Value, right: ir::Value) -> ir::Value {
        let (quick, compared) = rules::identical_words(code::scalar_machine(self.b), left, right);
        let (call, skip, done) = (
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
        );
        let equal = self.b.append_block_param(done, ir::types::I8);
        code::branch(self.b, compared, call, skip);
        self.b.switch_to_block(skip);
        code::jump(self.b, done, &[quick]);
        self.b.switch_to_block(call);
        let units = [left, right]
            .map(|held| rules::untag(code::scalar_machine(self.b), held, word::STRING_TAG));
        let compared = self.edge_call(Edge::StringsEqual, &units)[0];
        let flag = rules::is_nonzero(code::scalar_machine(self.b), compared);
        code::jump(self.b, done, &[flag]);
        self.b.switch_to_block(done);
        equal
    }

    /// Whether `held`, of a kind that may hold a value of another tag (`instance::Instance::Tagged`), holds an address
    /// tagged `tag`.
    pub(super) fn addresses(
        &mut self,
        held: Held,
        kind: &Val,
        tag: i64,
    ) -> Result<ir::Value, String> {
        let Held::Pointer(address) = held else {
            return Err(format!("{kind:?} held as no word"));
        };
        Ok(word::is_tagged(code::scalar_machine(self.b), address, tag))
    }

    /// Checks the dynamic word in `slot` holds neither `null` nor `undefined`, the run restarting as the engine's (which
    /// raises the read's TypeError itself) where it holds either.
    pub(super) fn non_nullish(&mut self, slot: usize, kind: &Val) -> Result<(), String> {
        let Held::Pointer(boxed) = self.read(slot, kind) else {
            return Err("a dynamic word held as no word".into());
        };
        let nullish = word::is_nullish(code::scalar_machine(self.b), boxed, code::UNDEFINED_WORD);
        self.restart_unless(|b, on, restart| code::branch(b, nullish, restart, on));
        Ok(())
    }

    /// The string the dynamic word in `slot` holds, as a test proved it does (`Val::StringProbe`): its address.
    pub(super) fn unboxed_string(&mut self, slot: usize, have: &Val) {
        if let Held::Pointer(boxed) = self.read(slot, have) {
            let address = rules::untag(code::scalar_machine(self.b), boxed, word::STRING_TAG);
            self.write(slot, &Val::Str, Held::Pointer(address));
        }
    }

    /// Checks each dynamic word a use of one kind reads (`dynamic::assumed`), the run restarting as the engine's where
    /// it holds another (which raises a null base's TypeError itself), and holds it as that kind from there on.
    pub(super) fn assume(
        &mut self,
        state: &mut [Val],
        instruction: WideInstruction,
    ) -> Result<(), String> {
        let uses = super::dynamic::assumed(&self.context(), instruction, state);
        for (register, kind) in uses.into_iter().flatten() {
            let Held::Pointer(boxed) = self.read(register, &state[register]) else {
                return Err("a dynamic word held as no word".into());
            };
            let machine = code::scalar_machine(self.b);
            let (holds, held) = match kind {
                Val::Number => (
                    word::is_number(machine, boxed),
                    Held::Number(word::unboxed_number(machine, boxed), RANK_NUMBER),
                ),
                ref kind => {
                    let tag = super::dynamic::tag(kind);
                    let address = rules::untag(machine, boxed, tag);
                    (word::is_tagged(machine, boxed, tag), Held::Pointer(address))
                }
            };
            self.restart_unless(|b, on, restart| code::branch(b, holds, on, restart));
            self.write(register, &kind, held);
            state[register] = kind;
        }
        Ok(())
    }
}
