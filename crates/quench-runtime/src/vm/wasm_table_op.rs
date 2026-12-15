//! The Wasm table and memory bulk operations as one VM operation (`Vm::wasm_table_op`): each word
//! operand is decoded by the index type its operation names (`TableOp::index_kinds`), then the
//! operation runs its staged rule. The interpreter's table steps, the u-jit's callout and the host's
//! call-out rows (`Protocol::Wasm`) all run it, so the semantics and the decoding exist once.

use super::*;
use crate::WasmType;
use crate::bytecode::{Register, WideInstruction};
use crate::staged::wasm_table_bulk::GROW_REFUSED;
use crate::staged::wasm_table_ops::{IndexKind, TableOp, copy_length_type};

/// The size a grow answers where the table cannot grow, as the word `wasm_table_op` returns.
const REFUSED_WORD: u64 = GROW_REFUSED as u64;
/// The word operands of a table operation, as `TableOp::index_kinds` lists them.
const TABLE_OP_OPERANDS: usize = 3;

impl Vm {
    /// The operation `op` over decoded operands: the one semantics the interpreter and the u-jit's
    /// callout both run. `tables` are the table (or, for `memory.init`, the memory) and the second
    /// table or segment, `words` the operation's `TableOp::words` (zero-extended indices), `value`
    /// its reference. Returns the result word: a get's reference bits, a size, a grow's size before
    /// (`REFUSED_WORD` where it cannot grow), else zero. Checks run before any write.
    pub fn wasm_table_op(
        &mut self,
        op: TableOp,
        tables: [Value; 2],
        words: [u64; 3],
        value: Value,
    ) -> Result<u64, JsError> {
        let [table, source] = tables;
        let [first, second, third] = words;
        Ok(match op {
            TableOp::Size => self.wasm_table_elements(table)?.len() as u64,
            TableOp::Get => self.wasm_table_get(table, first)?.to_bits(),
            TableOp::Set => {
                self.wasm_table_fill(table, first, value, 1)?;
                0
            }
            TableOp::Grow => self
                .wasm_table_grow(table, value, first)?
                .unwrap_or(REFUSED_WORD),
            TableOp::Fill => {
                self.wasm_table_fill(table, first, value, second)?;
                0
            }
            TableOp::Copy | TableOp::Init | TableOp::MemoryInit => {
                self.wasm_bulk_op(op, [table, source], [first, second, third])?;
                0
            }
            TableOp::SegmentDrop => 0,
        })
    }

    /// Runs the copy, `init` or `memory.init` operation `op` over its tables, or its memory and
    /// segment, with the operands `wasm_table_op` decoded.
    fn wasm_bulk_op(
        &mut self,
        op: TableOp,
        [table, source]: [Value; 2],
        [first, second, third]: [u64; 3],
    ) -> Result<(), JsError> {
        match op {
            TableOp::Copy => self.wasm_table_copy(table, source, first, second, third),
            TableOp::Init => self.wasm_table_init(table, source, first, second, third),
            _ => {
                let source = (source != Value::UNDEFINED).then_some(source);
                self.wasm_copy_bytes(table, source, first, second, third)
            }
        }
    }

    /// The table or segment operation `op` of instruction `i`, its registers read by `read`: the
    /// value it defines, if any. The interpreter's table steps and the host's call-out rows both run it.
    pub fn table_instruction(
        &mut self,
        op: TableOp,
        i: WideInstruction,
        read: impl Fn(&Self, Register) -> Value + Copy,
    ) -> Result<Option<Value>, JsError> {
        let (first_register, second_register) = op.bindings(i);
        let first = first_register.map_or(Value::UNDEFINED, |register| read(self, register));
        let source = second_register.map_or(Value::UNDEFINED, |register| read(self, register));
        let (first, source) = if op == TableOp::MemoryInit {
            (read(self, i.register_a()), first)
        } else {
            (first, source)
        };
        let [w0, w1, w2] = op.words(i).map(|word| word.map(|word| read(self, word)));
        let value = op
            .value(i)
            .map_or(Value::UNDEFINED, |register| read(self, register));
        let words = self.table_op_words(op, first, source, [w0, w1, w2])?;
        let word = self.wasm_table_op(op, [first, source], words, value)?;
        self.table_result(op, first, word)
    }

    /// The word operands of `op`, each decoded by the index type `TableOp::index_kinds` names for it;
    /// an absent operand reads as the first operand.
    fn table_op_words(
        &mut self,
        op: TableOp,
        first: Value,
        source: Value,
        words: [Option<Value>; TABLE_OP_OPERANDS],
    ) -> Result<[u64; TABLE_OP_OPERANDS], JsError> {
        let mut decoded = [0; TABLE_OP_OPERANDS];
        for ((slot, kind), word) in decoded.iter_mut().zip(op.index_kinds()).zip(words) {
            if let Some(kind) = kind {
                let ty = self.index_type_of(op, kind, first, source)?;
                *slot = self.wasm_index_operand(word.unwrap_or(first), ty)?;
            }
        }
        Ok(decoded)
    }

    /// The type of the index an operand of kind `kind` takes, in operation `op` over `first` and `source`.
    fn index_type_of(
        &self,
        op: TableOp,
        kind: IndexKind,
        first: Value,
        source: Value,
    ) -> Result<WasmType, JsError> {
        Ok(match kind {
            IndexKind::First if op == TableOp::MemoryInit => self.wasm_memory_index_type(first)?,
            IndexKind::First => self.wasm_table_index_type(first)?,
            IndexKind::Second => self.wasm_table_index_type(source)?,
            IndexKind::Length => copy_length_type(
                self.index_type_of(op, IndexKind::First, first, source)?,
                self.wasm_table_index_type(source)?,
            ),
            IndexKind::Word32 => WasmType::I32,
        })
    }

    /// The value table operation `op` defines: a get's reference, a size, or a grow's size before
    /// (none where the grow was refused); none for the rest.
    fn table_result(
        &mut self,
        op: TableOp,
        first: Value,
        word: u64,
    ) -> Result<Option<Value>, JsError> {
        Ok(match op {
            TableOp::Get => Some(Value::from_bits(word)),
            TableOp::Size => Some(self.encode_wasm_table_size(first, Some(word))?),
            TableOp::Grow => {
                Some(self.encode_wasm_table_size(first, (word != REFUSED_WORD).then_some(word))?)
            }
            _ => None,
        })
    }
}
