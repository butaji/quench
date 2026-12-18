//! Sequential composition of staged rows. Each expression specializes its row
//! with its own static operands. Only fallthrough supplies the next row's state.
//! Other edges retain the original result and never evaluate the suffix.

/// The fallthrough pattern binds the value or register state read by the
/// following expression. The last row owns all its edges, including fallthrough.
/// Expand in place so a projection can retain its tail calls and borrow its frame.
#[macro_export]
macro_rules! specialize_rows {
    ($next:pat => $last:expr $(,)?) => { $last };
    ($next:pat => $head:expr, $($tail:expr),+ $(,)?) => {
        match $head {
            $next => $crate::specialize_rows!($next => $($tail),+),
            stopped => stopped,
        }
    };
}

#[cfg(test)]
#[path = "composition/tests.rs"]
mod tests;
