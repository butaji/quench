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

mod numbers;
pub use numbers::{constant, scalar_machine};
pub use quench_runtime::staged::closed_numbers::{
    absent_equal, absent_number, absent_word as absent, maybe_equal, maybe_number, maybe_of_absent,
    maybe_of_optional, maybe_present, narrow, null_as_zero, number, number_bits, number_from_bits, optional_as_number,
    optional_number, optional_of_absent, optional_of_int32, optional_of_number, optional_present, present, widen,
    word_is,
};
mod control;
pub use control::{
    branch, branch_below, branch_on_answer, branch_on_nullish, branch_with, chosen, dispatch, jump, nonzero_or,
    cold_block, ret, unreachable,
};
pub use quench_runtime::staged::closed_numbers::sign_extended;
mod calls;
pub use calls::{call, call_protected};
mod memory;
pub use memory::{data_address, record_slot, slot_address};
/// The field access of a sealed record: the one load and store the closed rows make (`closed::field_read`, `field_write`).
pub use super::closed::{field_read, field_write};
