//! Cross platform FFI helpers.

/// A buffer to store the timezone name when calling the C API.
pub(crate) mod buffer {
    /// The longest name in the IANA time zone database is 32 ASCII characters long.
    pub const MAX_LEN: usize = 64;

    /// Return a buffer to store the timezone name.
    ///
    /// The buffer is used to store the timezone name when calling the C API.
    pub const fn tzname_buf() -> [u8; MAX_LEN] {
        [0; MAX_LEN]
    }
}
