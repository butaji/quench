//! What a closed projection's driver (`quench::aot`: the residual image, the strict replay) may emit besides
//! the staged rows (`closed::step`): its functions' structure (blocks, variables, calls, returns), the words
//! the build holds (constants, data addresses), a representation's widening to another its fact names, and
//! the dispatch over a sealed class set. The driver names entities (`ir`, `frontend`) but no instruction
//! builder: every instruction it wants is one of these or a row, so a hand-written handler does not compile.

pub mod float_live;
pub mod frontend;
pub mod ir;
pub use float_live::keep_floats;
pub mod trivial_params;
pub use trivial_params::remove_trivial_params;
mod words;
pub use words::{
    ABSENT_INT32, CLOSURE_RECORD_ALIGN, CLOSURE_TAG_MASK, NULL_INT32, NULL_NUMBER, UNDEFINED_WORD,
};
pub use quench_runtime::staged::closed_access::{STRING_LENGTH_BYTES, STRING_NON_ASCII};

mod numbers;
pub use numbers::{
    absent_as_null, absent_equal, constant, narrow, null_as_zero, null_number, number, number_bits,
    optional_as_number, optional_null_zero, optional_number, optional_of_number, optional_present,
    present, scalar_machine, widen,
};
mod control;
pub use control::{
    branch, branch_below, branch_on_answer, branch_on_nullish, branch_with, chosen, dispatch, jump, nonzero_or,
    ret, unreachable,
};
mod arithmetic;
pub use arithmetic::{
    conjoin, count, difference, incremented, is_null, non_negative, offset, scaled, sign_extended,
    sum, truncated,
};
mod calls;
pub use calls::{call, protected_call, table_call};
mod memory;
pub use memory::{data_address, slot_address};
pub use crate::compiled::emit_machine::raw_closed::{
    declare_variable, define_variable, enter_block, function_entry, import_user_function, new_block, read_variable,
    seal_all,
};
