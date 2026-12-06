//! Protocol misses of private names and defined fields (`protocol_family::PRIVATE`).

/// `DefineField`'s miss (the general step).
pub(crate) const DEFINE_FIELD: u8 = 0;
/// `DefinePrivateField`'s miss (the general step).
pub(crate) const DEFINE_PRIVATE_FIELD: u8 = 1;
/// `MarkPrivateName`'s miss (the general step).
pub(crate) const MARK_PRIVATE_NAME: u8 = 2;
/// `DefinePropertyRecord`'s miss (the general step).
pub(crate) const DEFINE_PROPERTY_RECORD: u8 = 3;
/// `CheckPrivate`'s miss (the general step).
pub(crate) const CHECK_PRIVATE: u8 = 4;
/// `CopyDataProperties`'s miss (the general step).
pub(crate) const COPY_DATA_PROPERTIES: u8 = 5;
/// `PrivateIn`'s miss (the general step).
pub(crate) const PRIVATE_IN: u8 = 6;
/// `GetField` of a private name's miss (`get_private_field_miss`).
pub(crate) const GET_PRIVATE_FIELD: u8 = 7;
