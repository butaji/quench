//! The interpreter's projection of a Stage-generic row: a `Concrete` wrapper declared by its shape.

/// Declares a `Concrete` wrapper of a Stage-generic row. The wrapper's parameters pass to `$row` after
/// `&mut Concrete::new()`, and its result is the row's. With `, admitted`, the row answers `Option<()>`
/// at a `()` miss and the wrapper answers whether it was admitted. Attributes (docs, `#[inline]`,
/// `#[cfg]`) pass through as written.
macro_rules! concrete_projection {
    ($(#[$meta:meta])* $vis:vis fn $name:ident($($param:ident: $ty:ty),* $(,)?) $(-> $ret:ty)? => $row:path) => {
        $(#[$meta])*
        $vis fn $name($($param: $ty),*) $(-> $ret)? {
            $row(&mut $crate::staged::Concrete::new(), $($param),*)
        }
    };
    ($(#[$meta:meta])* $vis:vis fn $name:ident($($param:ident: $ty:ty),* $(,)?) -> bool => $row:path, admitted) => {
        $(#[$meta])*
        $vis fn $name($($param: $ty),*) -> bool {
            $row(&mut $crate::staged::Concrete::new(), $($param,)* ()).is_some()
        }
    };
}

pub(super) use concrete_projection;
