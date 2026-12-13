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
mod tests {
    #[test]
    fn a_composition_is_a_row_with_the_same_exits() {
        let run = |x: i32| {
            specialize_rows!(Ok(x) =>
                specialize_rows!(Ok(x) => Ok(x + 1), x.checked_mul(2).ok_or("overflow")),
                if x < 0 { Err("branch") } else { Ok(x) },
                Ok(x / 2),
            )
        };
        assert_eq!(run(3), Ok(4));
        assert_eq!(run(-2), Err("branch"));
        assert_eq!(run(i32::MAX - 1), Err("overflow"));
    }
}
