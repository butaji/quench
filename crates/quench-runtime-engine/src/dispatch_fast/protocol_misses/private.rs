//! Protocol misses of private names and defined fields (`protocol_family::PRIVATE`).

use super::super::*;

/// The miss body of a private record whose site parameters are `parameters`.
pub(crate) const fn private_miss_of(parameters: u8) -> Handler {
    match parameters {
        DEFINE_PRIVATE_FIELD => super::super::private_steps::define_private_field_miss as Handler,
        MARK_PRIVATE_NAME => super::super::private_steps::mark_private_name_miss as Handler,
        CHECK_PRIVATE => super::super::private_steps::check_private_miss as Handler,
        _ => general_step_in_lane,
    }
}

/// `DefineField`'s miss (the general step).
pub(crate) const DEFINE_FIELD: u8 = 0;
/// `DefinePrivateField`'s miss (`private_steps::define_private_field_miss`).
pub(crate) const DEFINE_PRIVATE_FIELD: u8 = 1;
/// `MarkPrivateName`'s miss (`private_steps::mark_private_name_miss`).
pub(crate) const MARK_PRIVATE_NAME: u8 = 2;
/// `DefinePropertyRecord`'s miss (the general step).
pub(crate) const DEFINE_PROPERTY_RECORD: u8 = 3;
/// `CheckPrivate`'s miss (`private_steps::check_private_miss`).
pub(crate) const CHECK_PRIVATE: u8 = 4;
/// `CopyDataProperties`'s miss (the general step).
pub(crate) const COPY_DATA_PROPERTIES: u8 = 5;
/// `PrivateIn`'s miss (the general step).
pub(crate) const PRIVATE_IN: u8 = 6;
/// `GetField` of a private name's miss (`get_private_field_miss`).
pub(crate) const GET_PRIVATE_FIELD: u8 = 7;
