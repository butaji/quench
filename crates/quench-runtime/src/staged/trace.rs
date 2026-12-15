//! A recording stage: the operations a row runs, with every per-site operand a numbered hole.
//! A stencil stage numbers holes by call order, so a row must call `Stage::site` in an order
//! its operand values never change; this stage is the check (the same row over two sites
//! gives one trace, and only the hole values differ).

use quench_rows::ShapeId;

use super::machine::Machine;
use super::region::Access;
use super::wasm::Width;
use super::{AllocKind, ArenaStage, CallKind, Resolve, Stage, Table};
use crate::wasm::conversion::ScalarConversionOperator;
use crate::wasm::integer::I64BinaryOperator as IntegerBinary;

const fn load_cell_name(cell: LoadCell) -> &'static str {
    match cell {
        LoadCell::U8 => "load_u8",
        LoadCell::U16 => "load_u16",
        LoadCell::U32 => "load_u32",
        LoadCell::U64 => "load_u64",
        LoadCell::I8 => "load_i8",
        LoadCell::I16 => "load_i16",
        LoadCell::I32 => "load_i32",
        LoadCell::F32 => "load_f32",
        LoadCell::F64 => "load_f64",
    }
}

const fn store_cell_name(cell: StoreCell) -> &'static str {
    match cell {
        StoreCell::U8 => "store_u8",
        StoreCell::U16 => "store_u16",
        StoreCell::U32 => "store_u32",
        StoreCell::U64 => "store_u64",
        StoreCell::F32 => "store_f32",
        StoreCell::F64 => "store_f64",
    }
}

/// An operand: a fixed constant, or the numbered hole a `site` call made.
#[derive(Clone, Copy)]
pub(crate) struct Imm {
    value: u64,
    hole: Option<u32>,
}

impl From<u64> for Imm {
    fn from(value: u64) -> Self {
        Self { value, hole: None }
    }
}
impl From<u32> for Imm {
    fn from(value: u32) -> Self {
        Self::from(u64::from(value))
    }
}

/// The trace of one row run: operations with word numbers, and the value each hole took.
#[derive(Default)]
pub(crate) struct Trace {
    pub(crate) ops: Vec<String>,
    pub(crate) holes: Vec<u64>,
    words: u32,
}

impl Trace {
    fn word(&mut self, op: String) -> u32 {
        self.ops.push(op);
        self.words += 1;
        self.words - 1
    }

    fn operand(imm: Imm) -> String {
        imm.hole
            .map_or_else(|| format!("{:#x}", imm.value), |hole| format!("hole{hole}"))
    }
}

crate::projection!(Trace => Concrete);

/// The recorded name of an integer operator at `width`: the 64-bit names the rows have always traced.
fn operator_name(operator: IntegerBinary, width: Width) -> String {
    match (width, operator) {
        (Width::I64, IntegerBinary::Add) => "add".to_owned(),
        (Width::I64, IntegerBinary::Subtract) => "sub".to_owned(),
        (Width::I64, IntegerBinary::And) => "and".to_owned(),
        (Width::I64, IntegerBinary::Or) => "or".to_owned(),
        (Width::I64, IntegerBinary::ShiftRightUnsigned) => "shr".to_owned(),
        (width, operator) => format!("{operator:?} {width:?}"),
    }
}

impl Machine for Trace {
    type Word = u32;

    fn operate(&mut self, operator: IntegerBinary, width: Width, a: u32, b: u32) -> u32 {
        self.word(format!("{} w{a} w{b}", operator_name(operator, width)))
    }

    fn convert(&mut self, operator: ScalarConversionOperator, value: u32) -> u32 {
        let name = match operator {
            ScalarConversionOperator::PromoteF32 => "f32_to_f64".to_owned(),
            ScalarConversionOperator::DemoteF64 => "f64_to_f32".to_owned(),
            other => format!("{other:?}"),
        };
        self.word(format!("{name} w{value}"))
    }
}

impl Stage for Trace {
    type Proof = ();
    type Cond = u32;
    type Miss = ();
    type Imm = Imm;
    fn call(&mut self, kind: CallKind) {
        self.ops.push(format!("call {kind:?}"));
    }
    fn allocate(&mut self, kind: AllocKind) {
        self.ops.push(format!("allocate {kind:?}"));
    }
    fn heap_read(&mut self) {
        self.ops.push("heap_read".to_owned());
    }
    fn heap_write(&mut self) {
        self.ops.push("heap_write".to_owned());
    }

    fn site(&mut self, v: u64) -> Imm {
        self.holes.push(v);
        Imm {
            value: v,
            hole: Some(self.holes.len() as u32 - 1),
        }
    }
    fn constant(&mut self, bits: u64) -> u32 {
        self.word(format!("constant {bits:#x}"))
    }
    fn load_cell(&mut self, cell: LoadCell, _at: Access, base: u32, offset: i32) -> u32 {
        self.word(format!("{} w{base}+{offset}", load_cell_name(cell)))
    }
    fn load_site(&mut self, _at: Access, base: u32, offset: Imm) -> u32 {
        self.word(format!("load_site w{base}+{}", Self::operand(offset)))
    }
    fn load_table(&mut self, _at: Access, address: u32) -> u32 {
        self.word(format!("load_table w{address}"))
    }
    fn imm_word(&mut self, imm: Imm) -> u32 {
        self.word(format!("imm {}", Self::operand(imm)))
    }
    fn mul_imm(&mut self, a: u32, imm: impl Into<Imm>) -> u32 {
        self.word(format!("mul_imm w{a} {}", Self::operand(imm.into())))
    }
    fn sar32_imm(&mut self, a: u32, shift: u32) -> u32 {
        self.word(format!("sar32_imm w{a} {shift}"))
    }
    fn store_gate(&mut self, space: super::StagedRecordSpace, record_id: u32, value: u32) -> u32 {
        self.word(format!("store_gate {space:?} w{record_id} w{value}"))
    }
    fn immediate_store_open(&mut self) -> u32 {
        self.word("immediate_store_open".to_string())
    }
    fn ult(&mut self, a: u32, b: u32) -> u32 {
        self.word(format!("ult w{a} w{b}"))
    }
    fn eq(&mut self, a: u32, b: u32) -> u32 {
        self.word(format!("eq w{a} w{b}"))
    }
    /// The body is recorded once, over fresh carried words, and its exits are fresh words too.
    fn loop_words<const N: usize>(
        &mut self,
        init: [u32; N],
        mut body: impl FnMut(&mut Self, [u32; N]) -> (u32, [u32; N]),
    ) -> [u32; N] {
        let carried = init.map(|word| self.word(format!("loop_carried w{word}")));
        self.ops.push(format!("loop {carried:?}"));
        let (go_on, next) = body(self, carried);
        self.ops.push(format!("loop_back w{go_on} {next:?}"));
        std::array::from_fn(|index| self.word(format!("loop_exit {index} of {carried:?}")))
    }
    fn uextend32(&mut self, a: u32) -> u32 {
        self.word(format!("uextend32 w{a}"))
    }
    fn select(&mut self, cond: u32, then: u32, otherwise: u32) -> u32 {
        self.word(format!("select w{cond} w{then} w{otherwise}"))
    }
    fn store_cell(&mut self, cell: StoreCell, _at: Access, base: u32, offset: i32, value: u32) {
        self.ops
            .push(format!("{} w{base}+{offset} w{value}", store_cell_name(cell)));
    }
    fn f64_from_bits(&mut self, bits: u32) -> u32 {
        self.word(format!("f64_from_bits w{bits}"))
    }
    fn box_number(&mut self, number: super::Float64<u32>) -> u32 {
        self.word(format!("box_number w{}", number.word()))
    }
    fn box_float(&mut self, number: super::Float64<u32>) -> u32 {
        self.word(format!("box_float w{}", number.word()))
    }
    fn clamp_u8(&mut self, a: u32) -> u32 {
        self.word(format!("clamp_u8 w{a}"))
    }
    fn not(&mut self, cond: u32) -> u32 {
        self.word(format!("not w{cond}"))
    }
    fn any(&mut self, a: u32, b: u32) -> u32 {
        self.word(format!("any w{a} w{b}"))
    }
    fn pick(&mut self, cond: u32, then: u32, otherwise: u32) -> u32 {
        self.word(format!("pick w{cond} w{then} w{otherwise}"))
    }
    fn number_truthy(&mut self, bits: u32) -> u32 {
        self.word(format!("number_truthy w{bits}"))
    }
    fn shape_in(&mut self, shape: ShapeId, shapes: &[ShapeId]) -> u32 {
        self.word(format!("shape_in w{shape} {shapes:?}"))
    }
    fn shape_in_site(&mut self, shape: ShapeId, shapes: &[ShapeId]) -> u32 {
        let mut found = None;
        for &candidate in shapes {
            let candidate = self.site(u64::from(candidate.word()));
            let same = self.eq_imm(shape, candidate);
            found = Some(found.map_or(same, |any| self.any(any, same)));
        }
        found.unwrap_or_else(|| self.eq_imm(shape, u64::MAX))
    }
    fn choose(
        &mut self,
        cond: u32,
        then: impl FnOnce(&mut Self) -> u32,
        otherwise: impl FnOnce(&mut Self) -> u32,
    ) -> u32 {
        self.ops.push(format!("choose w{cond}"));
        let (a, b) = (then(self), otherwise(self));
        self.word(format!("join w{a} w{b}"))
    }
    fn guard(&mut self, cond: u32, _miss: ()) -> Option<()> {
        self.ops.push(format!("guard w{cond}"));
        Some(())
    }
    fn known(&self, _cond: u32) -> Option<bool> {
        None
    }
}

impl ArenaStage for Trace {
    fn table(&mut self, table: Table, _: Resolve) -> u32 {
        self.word(format!("table {table:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::staged::region::Region;

    #[test]
    fn load_cell_records_identical_trace_ops() {
        let access = Region::Elements.mutable();
        let (mut by_name, mut by_cell) = (Trace::default(), Trace::default());
        let (base, offset) = (0, 8);
        for (cell, loaded) in [
            (LoadCell::U8, by_name.load_u8(access, base, offset)),
            (LoadCell::U16, by_name.load_u16(access, base, offset)),
            (LoadCell::U32, by_name.load_u32(access, base, offset)),
            (LoadCell::U64, by_name.load_u64(access, base, offset)),
            (LoadCell::I8, by_name.load_i8(access, base, offset)),
            (LoadCell::I16, by_name.load_i16(access, base, offset)),
            (LoadCell::I32, by_name.load_i32(access, base, offset)),
            (LoadCell::F32, by_name.load_f32(access, base, offset)),
            (LoadCell::F64, by_name.load_f64(access, base, offset)),
        ] {
            assert_eq!(by_cell.load_cell(cell, access, base, offset), loaded);
        }
        assert_eq!(by_cell.ops, by_name.ops);
    }

    #[test]
    fn store_cell_records_identical_trace_ops() {
        let access = Region::Elements.mutable();
        let (mut by_name, mut by_cell) = (Trace::default(), Trace::default());
        let (base, val, offset) = (0, 1, 8);
        by_name.store_u8(access, base, offset, val);
        by_name.store_u16(access, base, offset, val);
        by_name.store_u32(access, base, offset, val);
        by_name.store_u64(access, base, offset, val);
        by_name.store_f32(access, base, offset, val);
        by_name.store_f64(access, base, offset, val);
        for cell in [
            StoreCell::U8,
            StoreCell::U16,
            StoreCell::U32,
            StoreCell::U64,
            StoreCell::F32,
            StoreCell::F64,
        ] {
            by_cell.store_cell(cell, access, base, offset, val);
        }
        assert_eq!(by_cell.ops, by_name.ops);
    }
}
