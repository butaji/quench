//! The interpreter's projection of a Stage-generic row: a `Concrete` wrapper declared by its shape.

/// Declares a `Concrete` wrapper of a Stage-generic row. The wrapper's parameters pass to `$row` after
/// `&mut Concrete::new()`, each through its conversion (`name: Ty as expr`, where `expr` may name the
/// parameter; a parameter without one passes as it is). `with (args)` appends extra arguments after
/// the parameters, and `map f` applies `f` to the row's result, which the wrapper answers. With
/// `admitted`, the row answers `Option<()>` at a `()` miss and the wrapper answers whether it was
/// admitted. With `direct`, `$row` is a plain function of the converted parameters, with no stage.
/// Attributes (docs, `#[inline]`, `#[cfg]`) pass through as written.
macro_rules! concrete_projection {
    ($(#[$meta:meta])* $vis:vis fn $name:ident($($param:ident: $ty:ty),* $(,)?) $(-> $ret:ty)? => $row:path, direct) => {
        $(#[$meta])*
        $vis fn $name($($param: $ty),*) $(-> $ret)? {
            $row($($param),*)
        }
    };
    ($(#[$meta:meta])* $vis:vis fn $name:ident($($param:ident: $ty:ty $(as $conv:expr)?),* $(,)?) -> bool => $row:path, admitted) => {
        $crate::staged::concrete_projection::concrete_projection!(
            $(#[$meta])* $vis fn $name($($param: $ty $(as $conv)?),*) -> bool => $row, with ((),), map |answer: Option<()>| answer.is_some()
        );
    };
    ($(#[$meta:meta])* $vis:vis fn $name:ident($($param:ident: $ty:ty $(as $conv:expr)?),* $(,)?) $(-> $ret:ty)? => $row:path $(, with ($($extra:expr),* $(,)?))? $(, map $map:expr)? $(,)?) => {
        $(#[$meta])*
        $vis fn $name($($param: $ty),*) $(-> $ret)? {
            $crate::staged::concrete_projection::concrete_finish!(
                $($map)? ; $row(&mut $crate::staged::Concrete::new(), $($crate::staged::concrete_projection::concrete_arg!($param $(as $conv)?),)* $($($extra,)*)?)
            )
        }
    };
}

/// The argument a wrapper's parameter passes to its row: the parameter itself, or its conversion.
macro_rules! concrete_arg {
    ($param:ident) => {
        $param
    };
    ($param:ident as $conv:expr) => {
        $conv
    };
}

/// The answer of a wrapper: the row's result, or `$map` applied to it.
macro_rules! concrete_finish {
    (; $call:expr) => {
        $call
    };
    ($map:expr ; $call:expr) => {
        ($map)($call)
    };
}

pub(super) use concrete_arg;
pub(super) use concrete_finish;
pub(super) use concrete_projection;
