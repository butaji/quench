//! The place arms: `at_place!` runs a body with the place code as a constant, and `on_place!` calls a generic
//! function for a place's code and hole (`places.rs` names them, the frame impls use them).

/// `$body` with `$P` the constant of the place code `$place` (a run-time value that the row's constants
/// fold): one arm per place code, so a generic `f::<$P, _>` names the instance of that place.
macro_rules! at_place {
    ($place:expr, |$P:ident| $body:expr) => {
        match $place {
            0 => {
                const $P: u8 = 0;
                $body
            }
            1 => {
                const $P: u8 = 1;
                $body
            }
            2 => {
                const $P: u8 = 2;
                $body
            }
            3 => {
                const $P: u8 = 3;
                $body
            }
            4 => {
                const $P: u8 = 4;
                $body
            }
            5 => {
                const $P: u8 = 5;
                $body
            }
            6 => {
                const $P: u8 = 6;
                $body
            }
            7 => {
                const $P: u8 = 7;
                $body
            }
            8 => {
                const $P: u8 = 8;
                $body
            }
            9 => {
                const $P: u8 = 9;
                $body
            }
            10 => {
                const $P: u8 = 10;
                $body
            }
            _ => {
                const $P: u8 = 11;
                $body
            }
        }
    };
}
pub(crate) use at_place;

/// `f::<code, hole>(args)` of the place `$place`: one arm per code and hole where the hole matters (a frame slot, an
/// immediate, a constant), one per code at hole 0 for a pinned register, which reads no hole. With the place chosen
/// first (`Places::place`), a row's helper is 24 arms before its constants fold them, not 48 (16 codes x 3 holes).
macro_rules! on_place {
    ($place:expr, $f:ident($($arg:expr),*)) => {{
        match ($place.code, $place.hole) {
            (0, 0) => $f::<0, 0>($($arg),*), (0, HOLE_A) => $f::<0, HOLE_A>($($arg),*), (0, _) => $f::<0, HOLE_B>($($arg),*),
            (1, 0) => $f::<1, 0>($($arg),*), (1, HOLE_A) => $f::<1, HOLE_A>($($arg),*), (1, _) => $f::<1, HOLE_B>($($arg),*),
            (2, 0) => $f::<2, 0>($($arg),*), (2, HOLE_A) => $f::<2, HOLE_A>($($arg),*), (2, _) => $f::<2, HOLE_B>($($arg),*),
            (3, 0) => $f::<3, 0>($($arg),*), (3, HOLE_A) => $f::<3, HOLE_A>($($arg),*), (3, _) => $f::<3, HOLE_B>($($arg),*),
            (4, _) => $f::<4, 0>($($arg),*), (5, _) => $f::<5, 0>($($arg),*), (6, _) => $f::<6, 0>($($arg),*), (7, _) => $f::<7, 0>($($arg),*),
            (8, _) => $f::<8, 0>($($arg),*), (9, _) => $f::<9, 0>($($arg),*), (10, _) => $f::<10, 0>($($arg),*), _ => $f::<11, 0>($($arg),*),
        }
    }};
}
pub(crate) use on_place;

/// `f::<place, hole>` of the place `register` names.
macro_rules! by_place {
    ($self:ident, $register:expr, $f:ident($($arg:expr),*)) => {{
        let place = $self.place($register);
        on_place!(place, $f($($arg),*))
    }};
}
pub(crate) use by_place;
