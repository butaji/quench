//! Numeric loop protocol shared by bytecode emission and the preparation helper.
//! A remaining count excludes the initial iteration.

pub(crate) const MODE_SKIP: i64 = 0;
pub(crate) const MODE_ASC: i64 = 1;
pub(crate) const MODE_DESC: i64 = -1;
pub(crate) const MODE_REM: i64 = 2;
