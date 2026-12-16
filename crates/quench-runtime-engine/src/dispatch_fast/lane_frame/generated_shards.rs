//! The generated row shards: `generated_row_handler` picks each row's shard module, whose body is `generated_row.rs`.

use super::*;

/// Whether a view can select accumulator field `acc` for opcode `op`'s record
/// (`accumulator_field`): a register field it reads, or the first register of its register pair.
const fn accumulator_readable(op: Op, acc: u8) -> bool {
    let fields = quench_runtime::bytecode::InstructionField::ALL;
    let mut at = 0;
    while at < fields.len() {
        if fields[at].accumulator() == acc && op.field_layout(fields[at]).reads_register() {
            return true;
        }
        at += 1;
    }
    acc == ACC_PAIR && matches!(op.immediate_layout(), ImmediateLayout::RegisterPair)
}

/// Only element operations and stores consume the program's key rule. An
/// undecoded boolean flag forwards it to the row installed by requickening.
const fn uses_key_rule<const OP: u16, const FLAG: u8>() -> bool {
    let op = LaneFields::<OP, FLAG>::OPCODE;
    element_row(op)
        || quench_runtime::staged::element_write_family(op)
        || op.field_store().is_some()
        || crate::dispatch_fast::sink_site(FLAG)
        || (LaneFields::<OP, FLAG>::FLAG_ROLE && FLAG == FLAG_UNREAD)
}

pub(crate) const fn is_store_row<const OP: u16, const FLAG: u8>() -> bool {
    LaneFields::<OP, FLAG>::OPCODE.field_store().is_some()
}

pub(crate) const fn is_property_read_row<const OP: u16, const FLAG: u8>() -> bool {
    matches!(
        LaneFields::<OP, FLAG>::OPCODE.staged(),
        Some(quench_runtime::bytecode::Decoder::Property)
    ) && OP == crate::dispatch_fast::FIELD_LEAF_READ
        && !is_store_row::<OP, FLAG>()
}

pub(crate) const fn is_this_store_row<const OP: u16, const FLAG: u8>() -> bool {
    matches!(
        LaneFields::<OP, FLAG>::OPCODE.field_store(),
        Some(quench_runtime::bytecode::FieldStore {
            receiver: quench_runtime::bytecode::StoreReceiver::This,
            ..
        })
    )
}

pub(crate) const fn is_notes_row<const OP: u16, const FLAG: u8>() -> bool {
    crate::dispatch_fast::operand_feedback::notes_number_operands(
        LaneFields::<OP, FLAG>::OPCODE,
    )
}

const fn is_non_plan_read_site(flag: u8) -> bool {
    crate::dispatch_fast::private_field_site(flag)
        || crate::dispatch_fast::general_site(flag)
        || crate::dispatch_fast::cached_field_site(flag)
        || crate::dispatch_fast::inherited_site(flag)
        || crate::dispatch_fast::nested_site(flag)
        || crate::dispatch_fast::sink_site(flag)
}

const fn is_special_plan_read_site(flag: u8) -> bool {
    crate::dispatch_fast::cell_own_site(flag)
        || crate::dispatch_fast::own_constant_site(flag)
        || crate::dispatch_fast::length_site(flag)
        || crate::dispatch_fast::host_read_site(flag)
        || crate::dispatch_fast::getter_site(flag)
}

const fn is_entry_or_primitive_read_site(flag: u8) -> bool {
    flag == crate::dispatch_fast::STRING_SITE
        || flag == crate::dispatch_fast::NUMBER_SITE
        || crate::dispatch_fast::entry_site(flag)
        || crate::dispatch_fast::held_site(flag)
}

pub(crate) const fn is_own_field_read_site(flag: u8) -> bool {
    flag == crate::dispatch_fast::LOCAL_FIELD_SITE
        || crate::dispatch_fast::returning_field_site(flag)
        || (!is_non_plan_read_site(flag)
            && !is_special_plan_read_site(flag)
            && !is_entry_or_primitive_read_site(flag))
}

type PropertyReadStepFn<const ACC: u8> = fn(
    &mut quench_runtime::staged::Concrete<quench_runtime::staged::Arenas>,
    &mut LaneFrame<ACC>,
    quench_runtime::staged::Operation<u64, ()>,
    Option<quench_runtime::staged::property::OwnRead>,
) -> Step<u64, LaneControl>;

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_own_read<const ACC: u8>(
    stage: &mut quench_runtime::staged::Concrete<quench_runtime::staged::Arenas>,
    frame: &mut LaneFrame<ACC>,
    operation: quench_runtime::staged::Operation<u64, ()>,
    own: Option<quench_runtime::staged::property::OwnRead>,
) -> Step<u64, LaneControl> {
    let Some(read) = own else {
        return Step::Unresolved;
    };
    quench_runtime::staged::property::property_step_with::<
        quench_runtime::staged::op_kind::kind_types::GetField_,
        _,
        _,
        _,
    >(stage, frame, operation, |_| read)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_plan_read<const ACC: u8>(
    stage: &mut quench_runtime::staged::Concrete<quench_runtime::staged::Arenas>,
    frame: &mut LaneFrame<ACC>,
    operation: quench_runtime::staged::Operation<u64, ()>,
    _own: Option<quench_runtime::staged::property::OwnRead>,
) -> Step<u64, LaneControl> {
    quench_runtime::staged::property::property_step_with::<
        quench_runtime::staged::op_kind::kind_types::GetField_,
        _,
        _,
        _,
    >(stage, frame, operation, quench_runtime::staged::PropertyFrame::plans)
}

pub(crate) const fn select_property_read_step<const ACC: u8, const FLAG: u8>()
-> PropertyReadStepFn<ACC> {
    if is_own_field_read_site(FLAG) {
        step_own_read::<ACC>
    } else {
        step_plan_read::<ACC>
    }
}

/// The generated rows of the `this` sites the lane trusts (`trusted_this_row`): the same body, whose frame
/// trusts the activation's `this` as a direct object, which every lane binding of `this` checked once
/// (`dispatch_fast::note_lane_this`). Any requicken or sibling it takes is an untrusted row's.
pub(crate) mod trusted_this_rows {
    use super::super::*;
    const TRUSTS_THIS: bool = true;
    include!("../generated_row.rs");
}
// One codegen unit per shard: each module is the same body over the activation's untrusted `this`, and
// `generated_row_handler` names the instance of the shard `row_shard` picks.
macro_rules! untrusted_row_shards {
    (@all [$($key:ident $shard:ident)*]) => {
        handler_modules!([$($shard)*] {
            use super::super::*;
            include!("../generated_row.rs");
        });
        /// The lane handler of opcode `OP`'s staged row at accumulator field `ACC` and site fact `FLAG`
        /// (`generated_row!`, `generated_row.rs`). Its instances are many and large, and rustc keeps all
        /// instances of one function in its module's codegen unit, so the body lives in `ROW_SHARDS` shard
        /// modules, a run of them per staged step family (`row_shard`). Only constant evaluation may call this
        /// (`generated_row!`): a compiled call would name every shard's instance.
        /// `TYPED` is the program's key rule (`KeyRule::TypedValue`), fixed per installed row; the row's shard
        /// (`row_shard`) leaves it out, so both instances share one shard module.
        pub(crate) const fn generated_row_handler<const OP: u16, const ACC: u8, const FLAG: u8, const TYPED: bool>() -> Handler {
            // LaneRow keeps the requested RowKind. Select only the code that can run:
            // an unread accumulator used to instantiate a handler that just jumped here.
            if ACC != ACC_NONE && !accumulator_readable(LaneFields::<OP, FLAG>::OPCODE, ACC) {
                return generated_row_handler::<OP, ACC_NONE, FLAG, TYPED>();
            }
            // Keep the installed RowKind, including TYPED, even when both programs
            // can execute the same handler.
            if TYPED && !uses_key_rule::<OP, FLAG>() {
                return generated_row_handler::<OP, ACC, FLAG, false>();
            }
            select_handler!(crate::dispatch_fast::row_shard(&[OP], &[OP as u64, FLAG as u64, ACC as u64]),
                [$($key $shard)*], [] generated_row [OP, ACC, FLAG, TYPED])
        }
    };
}
row_shards!(untrusted_row_shards);
