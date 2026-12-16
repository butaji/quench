//! The lane's operator capability (`ArithFrame`) over its operands, written once (`lane_arith_frame!`) for each
//! frame that holds the lane's operand reads: the lane frame and an operator row's own (`OperatorFrame`).

use quench_runtime::staged::Arenas;
use super::*;

/// `ArithFrame` for the lane frame type `$frame<ACC>`, which holds the register file (`registers`, `read_value`),
/// the record's operand reads (`reads`) and its operand feedback (`feedback`), and answers whether its int32
/// operands are proved (`operands_int()`), its pure operators (`operators()`) and its steady decisions
/// (`decisions()`).
macro_rules! lane_arith_frame {
    ($frame:ident) => {
        impl<const ACC: u8> $frame<ACC> {
            /// The truth of the lane's binary operator of its operands (`ArithFrame::general_decision`): the lane's
            /// steady decision where the row carries it, else the pure operator's boolean (a relation's, an
            /// equality's). A value that is no boolean leaves the row, whose ToBoolean is the interpreter's. The
            /// operands are read in the row and decided out of line over their values (`Decisions::decide`,
            /// `generic_binary_values`), so no call takes the frame and the row keeps it in registers.
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn frame_general_decision(
                &mut self,
                stage: &mut Concrete<Arenas>,
                binary: GeneralBinary,
            ) -> Option<(u64, Boxing)> {
                let Some(decisions) = self.decisions() else {
                    return self
                        .general_binary(stage, binary)
                        .filter(|&(word, _)| Value::from_bits(word).as_bool().is_some());
                };
                let [left, right] = self.binary_operands(stage, binary)?;
                decisions
                    .decide(binary.operator, left, right)
                    .map(|holds| (Value::boolean(holds).to_bits(), Boxing::Value))
            }

            /// The values of a binary operator's operands, each a register or a constant the frame reads.
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn binary_operands(
                &mut self,
                stage: &mut Concrete<Arenas>,
                GeneralBinary { left, right, .. }: GeneralBinary,
            ) -> Option<[Value; 2]> {
                Some([
                    Value::from_bits(self.operand_word(stage, left)?),
                    Value::from_bits(self.operand_word(stage, right)?),
                ])
            }
        }

        impl<const ACC: u8> ArithFrame<Concrete<Arenas>> for $frame<ACC> {
            type Number = Float64<u64>;

            /// The lane's unary operator of the register `source`, by the running lane's pure operator, called out of line
            /// with the operand's value, so no call takes the frame.
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn general_unary(
                &mut self,
                _stage: &mut Concrete<Arenas>,
                operator: u32,
                source: Register,
            ) -> Option<(u64, Boxing)> {
                let cx = self.operators()?;
                let operand = self.read_value(source);
                // SAFETY: the running lane's context, live for the row's step.
                unsafe { generic_unary_values(cx, operator, operand) }
                    .map(|value| (value.to_bits(), Boxing::Value))
            }
            /// The lane's binary operator of its operands, by the running lane's pure operator: the row reads the operands
            /// and calls the operator out of line with their values, so no call takes the frame.
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn general_binary(
                &mut self,
                stage: &mut Concrete<Arenas>,
                binary: GeneralBinary,
            ) -> Option<(u64, Boxing)> {
                let cx = self.operators()?;
                let [left, right] = self.binary_operands(stage, binary)?;
                // SAFETY: the running lane's context, live for the row's step.
                unsafe { generic_binary_values(cx, binary.operator, left, right) }
                    .map(|value| (value.to_bits(), Boxing::Value))
            }
            /// In the row (`frame_general_decision`): only its decision over the operands' values runs out of line.
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn general_decision(
                &mut self,
                stage: &mut Concrete<Arenas>,
                binary: GeneralBinary,
            ) -> Option<(u64, Boxing)> {
                self.frame_general_decision(stage, binary)
            }
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn observe_operands(
                &mut self,
                stage: &mut Concrete<Arenas>,
                [left, right]: [Operand; 2],
                fact: quench_runtime::staged::OperandObservation,
            ) {
                let Some((cx, ip)) = self.feedback else {
                    return;
                };
                let unread = Value::integer(0).to_bits();
                let pair = (
                    Value::from_bits(self.operand_word(stage, left).unwrap_or(unread)),
                    Value::from_bits(self.operand_word(stage, right).unwrap_or(unread)),
                );
                if fact == quench_runtime::staged::OperandObservation::GeneralComparison
                    && Value::int_pair(pair.0, pair.1).is_some()
                {
                    return;
                }
                // SAFETY: the frame holds feedback only for a record with an operand byte.
                unsafe { crate::dispatch_fast::operand_feedback::note_widened(cx, ip, pair) };
                self.feedback = None;
            }
            /// A register's word, or the constant or local the record names.
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn operand_word(&mut self, stage: &mut Concrete<Arenas>, operand: Operand) -> Option<u64> {
                match operand.register_index() {
                    Some(register) => Some(self.read(stage, register)),
                    None => self.reads.word(operand).map(Value::to_bits),
                }
            }

            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn int_operand(
                &mut self,
                stage: &mut Concrete<Arenas>,
                operand: Operand,
                _miss: (),
            ) -> Option<Int32<u64>> {
                if let Some(register) = operand.register_index() {
                    return self.int_register(stage, register, ());
                }
                Int32::checked(self.reads.word(operand)?, &FactEdge::at(EdgeEvent::Miss))
            }

            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn int_register(
                &mut self,
                stage: &mut Concrete<Arenas>,
                register: Register,
                _miss: (),
            ) -> Option<Int32<u64>> {
                let edge = FactEdge::at(EdgeEvent::Miss);
                if ACC != ACC_NONE {
                    return Int32::checked(Value::from_bits(self.read(stage, register)), &edge);
                }
                if self.operands_int() {
                    return Some(Int32::by_fact(quench_edge::Held::pinned(
                        u64::from(self.registers.get(register).to_bits() as u32),
                        quench_edge::Pinned::int32(),
                    )));
                }
                // A tagged register's guard can test the tag half directly in memory.
                self.registers.int(register, &edge)
            }

            #[inline]
            fn available_int(
                &mut self,
                stage: &mut Concrete<Arenas>,
                operand: Operand,
            ) -> Option<quench_runtime::staged::Int32<u64>> {
                self.int_operand(stage, operand, ())
            }

            /// The program constant a constant operand names (`Reads::word`), which the numeric stage folds.
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn constant_operand(&mut self, operand: Operand) -> Option<Value> {
                if operand.kind() == Some(quench_runtime::bytecode::OperandKind::Constant) {
                    self.reads.word(operand)
                } else {
                    None
                }
            }

            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn number_operand(
                &mut self,
                stage: &mut Concrete<Arenas>,
                operand: Operand,
                _miss: (),
            ) -> Option<Float64<u64>> {
                let word = self.operand_word(stage, operand)?;
                Float64::checked(Value::from_bits(word), &FactEdge::at(EdgeEvent::Miss))
            }

            /// The constructor's live `prototype` link, where the VM proved its `instanceof` steady: the
            /// interpreter reads it from the objects each time, so it needs no dependency.
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn stable_prototype(
                &mut self,
                _stage: &mut Concrete<Arenas>,
                constructor: Register,
            ) -> Option<u64> {
                self.decisions()?
                    .prototype(self.read_value(constructor))
                    .map(u64::from)
            }

            /// ToInt32 of an operand, as the bitwise operators read it: the staged `Int32::guard_truncating`, so the
            /// lane computes no conversion of its own (an int32 is its own, a Boolean its 0 or 1, a Number truncates).
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn int32_operand(
                &mut self,
                stage: &mut Concrete<Arenas>,
                operand: Operand,
                miss: (),
            ) -> Option<Int32<u64>> {
                let word = self.operand_word(stage, operand)?;
                Int32::guard_truncating(stage, word, miss, &FactEdge::at(EdgeEvent::Miss))
            }

            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn prove_number(
                &mut self,
                _stage: &mut Concrete<Arenas>,
                register: Register,
                _miss: (),
            ) -> Option<Float64<u64>> {
                Float64::checked(self.read_value(register), &FactEdge::at(EdgeEvent::Miss))
            }

            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn int_result(&mut self, _stage: &mut Concrete<Arenas>, word: u64) -> u64 {
                Value::integer(word as u32 as i32).to_bits()
            }

            #[inline]
            fn miss(&self) {}
            #[inline]
            fn int_fact(&self) -> Boxing {
                Boxing::Value
            }
            /// The lane's registers hold tagged words, so a Number is defined as its boxed word.
            #[inline]
            fn tagged_number_fact(&self) -> Option<Boxing> {
                Some(Boxing::Value)
            }
            #[inline]
            fn number_fact(&self) -> Boxing {
                Boxing::Double
            }
            /// A row that holds the lane's pure binary (`binary_values`, a generic row's) asks it where its
            /// words leave an operator, as a string key's `"k" + i`: an answer it declines stays unresolved.
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn general_operators(&self) -> bool {
                self.operators().is_some()
            }
        }
    };
}

lane_arith_frame!(LaneFrame);

impl<const ACC: u8> NumericFrame<Concrete<Arenas>> for LaneFrame<ACC> {
    const STEP_SHARD: u8 = ACC;
}
