//! The generated row shards: `generated_row_handler` picks each row's shard module, whose body is
//! specialized to its shard family so unrelated opcode families never instantiate dead CTFE branches.

use super::*;

include!("../generated_row_ordinary.rs");
include!("../generated_row_flag.rs");
include!("../generated_row_element.rs");
include!("../generated_row_store.rs");
include!("../generated_row_property.rs");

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

macro_rules! define_property_shard {
    ($name:ident, $trusts_this:expr) => {
        define_ordinary_row!(inline ordinary_row, $trusts_this);
        define_store_row!(property_store_row, $trusts_this);
        define_property_rows!(
            property_read_private_row,
            property_read_general_row,
            property_read_cached_row,
            property_read_planned_row,
            $trusts_this
        );
        const fn select_row<const OP: u16, const ACC: u8, const FLAG: u8, const TYPED: bool>() -> Handler {
            if is_property_read_row::<OP, FLAG>() {
                if crate::dispatch_fast::private_field_site(FLAG) {
                    property_read_private_row::<OP, ACC, FLAG, TYPED>
                } else if crate::dispatch_fast::general_site(FLAG) {
                    property_read_general_row::<OP, ACC, FLAG, TYPED>
                } else if crate::dispatch_fast::cached_field_site(FLAG) {
                    property_read_cached_row::<OP, ACC, FLAG, TYPED>
                } else {
                    property_read_planned_row::<OP, ACC, FLAG, TYPED>
                }
            } else if is_store_row::<OP, FLAG>() {
                property_store_row::<OP, ACC, FLAG, TYPED>
            } else {
                ordinary_row::<OP, ACC, FLAG, TYPED>
            }
        }
        view_handler! {
            pub(crate) fn $name<OP: u16, ACC: u8, FLAG: u8, TYPED: bool>(_cx, r, ip, _i, view) {
                sibling!(const { select_row::<OP, ACC, FLAG, TYPED>() }, r, ip, view)
            }
        }
    };
}

macro_rules! define_numeric_shard {
    ($name:ident) => {
        define_ordinary_row!(inline ordinary_row, false);
        define_flag_unread_row!(flag_unread_row);
        const fn select_row<const OP: u16, const ACC: u8, const FLAG: u8, const TYPED: bool>() -> Handler {
            if LaneFields::<OP, FLAG>::FLAG_ROLE && FLAG == FLAG_UNREAD {
                flag_unread_row::<OP, ACC, FLAG, TYPED>
            } else {
                ordinary_row::<OP, ACC, FLAG, TYPED>
            }
        }
        view_handler! {
            pub(crate) fn $name<OP: u16, ACC: u8, FLAG: u8, TYPED: bool>(_cx, r, ip, _i, view) {
                sibling!(const { select_row::<OP, ACC, FLAG, TYPED>() }, r, ip, view)
            }
        }
    };
}

macro_rules! define_keyed_shard {
    ($name:ident) => {
        define_ordinary_row!(inline ordinary_row, false);
        define_flag_unread_row!(flag_unread_row);
        define_element_rows!(element_span_store_row, element_access_row, false);
        const fn select_row<const OP: u16, const ACC: u8, const FLAG: u8, const TYPED: bool>() -> Handler {
            let op = LaneFields::<OP, FLAG>::OPCODE;
            if FLAG == FLAG_SET && ACC == ACC_NONE && quench_runtime::staged::element_write_family(op) {
                element_span_store_row::<OP, ACC, FLAG, TYPED>
            } else if LaneFields::<OP, FLAG>::FLAG_ROLE && FLAG == FLAG_UNREAD {
                flag_unread_row::<OP, ACC, FLAG, TYPED>
            } else if element_row(op) {
                element_access_row::<OP, ACC, FLAG, TYPED>
            } else {
                ordinary_row::<OP, ACC, FLAG, TYPED>
            }
        }
        view_handler! {
            pub(crate) fn $name<OP: u16, ACC: u8, FLAG: u8, TYPED: bool>(_cx, r, ip, _i, view) {
                sibling!(const { select_row::<OP, ACC, FLAG, TYPED>() }, r, ip, view)
            }
        }
    };
}

/// The generated rows of the `this` sites the lane trusts (`trusted_this_row`): the same body, whose frame
/// trusts the activation's `this` as a direct object, which every lane binding of `this` checked once
/// (`dispatch_fast::note_lane_this`). Any requicken or sibling it takes is an untrusted row's.
pub(crate) mod trusted_this_rows {
    #[allow(unused_imports)]
    use super::super::*;
    define_property_shard!(generated_row, true);
}

handler_modules!([
    generated_rows_0 generated_rows_1 generated_rows_2 generated_rows_3
    generated_rows_4 generated_rows_5 generated_rows_6 generated_rows_7
    generated_rows_8
] {
    #[allow(unused_imports)]
    use super::super::*;
    define_numeric_shard!(generated_row);
});

handler_modules!([
    generated_rows_9 generated_rows_10 generated_rows_11 generated_rows_12
    generated_rows_13 generated_rows_14 generated_rows_15
    generated_rows_21 generated_rows_22 generated_rows_23 generated_rows_24
    generated_rows_25 generated_rows_26 generated_rows_27 generated_rows_28
    generated_rows_29 generated_rows_30 generated_rows_31 generated_rows_32
    generated_rows_33 generated_rows_34 generated_rows_35 generated_rows_36
    generated_rows_37 generated_rows_38 generated_rows_39
] {
    #[allow(unused_imports)]
    use super::super::*;
    define_ordinary_row!(pub generated_row, false);
});

handler_modules!([generated_rows_16 generated_rows_17 generated_rows_18] {
    #[allow(unused_imports)]
    use super::super::*;
    define_property_shard!(generated_row, false);
});

handler_modules!([generated_rows_19 generated_rows_20] {
    #[allow(unused_imports)]
    use super::super::*;
    define_keyed_shard!(generated_row);
});

// Verify at compile time that `row_shard` routes every opcode with specialized behavior to a shard
// group that carries its specialized handler.
const _: () = {
    let mut index = 0usize;
    while index < Op::COUNT {
        let Some(op) = Op::from_index(index) else {
            panic!("valid op index")
        };
        let shard = crate::dispatch_fast::row_shard(&[index as u16], &[0]);
        let is_prop = matches!(
            shard,
            crate::dispatch_fast::RowShard::s16
                | crate::dispatch_fast::RowShard::s17
                | crate::dispatch_fast::RowShard::s18
        );
        let is_keyed = matches!(
            shard,
            crate::dispatch_fast::RowShard::s19 | crate::dispatch_fast::RowShard::s20
        );
        let is_numeric = matches!(
            shard,
            crate::dispatch_fast::RowShard::s0
                | crate::dispatch_fast::RowShard::s1
                | crate::dispatch_fast::RowShard::s2
                | crate::dispatch_fast::RowShard::s3
                | crate::dispatch_fast::RowShard::s4
                | crate::dispatch_fast::RowShard::s5
                | crate::dispatch_fast::RowShard::s6
                | crate::dispatch_fast::RowShard::s7
                | crate::dispatch_fast::RowShard::s8
        );
        assert!(
            !(index as u16 == crate::dispatch_fast::FIELD_LEAF_READ || op.field_store().is_some())
                || is_prop,
            "property read and store ops map to Property shards"
        );
        assert!(!element_row(op) || is_keyed, "element ops map to Keyed shards");
        assert!(
            !matches!(
                op.immediate_role(),
                quench_runtime::bytecode::ImmediateRole::BooleanFlag
            ) || (is_numeric || is_keyed),
            "BooleanFlag ops map to Numeric or Keyed shards"
        );
        index += 1;
    }
};

// One codegen unit per shard: `generated_row_handler` picks the shard module by opcode family.
macro_rules! untrusted_row_shards {
    (@all [$($key:ident $shard:ident)*]) => {
        /// The lane handler of opcode `OP`'s staged row at accumulator field `ACC` and site fact `FLAG`
        /// (`generated_row!`). Its instances are partitioned by staged step family across `ROW_SHARDS` shard
        /// modules (`row_shard`), and each family compiles only its own opcode handlers.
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
