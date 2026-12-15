//! `forward_stage!`: the forwarding impls of a wrapper stage or frame, generated from a list of
//! signatures. Each method calls the same method of the wrapped `field`; a stage argument is
//! forwarded through `via`, a word or condition argument is unwrapped by `lower` or `lower_cond`,
//! and the result is paired again by `lift` or `lift_cond`. A method whose body is anything else is
//! written by hand next to the macro.

/// The `via`, `lower` and `lift` hook of a wrapper that holds the inner stage's own words and
/// conditions: each passes through unchanged.
pub(super) fn identity<T>(value: T) -> T {
    value
}

/// The result of a forwarded call, paired by the wrapper's `lift` hooks: `pass` leaves it as it is,
/// `word` and `cond` pair a whole result, and `opt_word`, `opt_cond` and `opt_pair` pair the word or
/// condition inside an `Option`, or the word of an `(word, fact)` pair inside one.
macro_rules! forward_result {
    (pass, $word:path, $cond:path, $call:expr) => {
        $call
    };
    (word, $word:path, $cond:path, $call:expr) => {
        $word($call)
    };
    (cond, $word:path, $cond:path, $call:expr) => {
        $cond($call)
    };
    (opt_word, $word:path, $cond:path, $call:expr) => {
        ($call).map($word)
    };
    (opt_cond, $word:path, $cond:path, $call:expr) => {
        ($call).map($cond)
    };
    (opt_pair, $word:path, $cond:path, $call:expr) => {
        ($call).map(|(word, fact)| ($word(word), fact))
    };
}

/// One argument of a forwarded call: a `word` or `cond` argument is unwrapped to its inner half, a
/// `stage` argument is the wrapper stage's inner stage, and any other argument passes as it is.
macro_rules! forward_arg {
    ([$lower:path, $lower_cond:path, $via:path], word $arg:ident) => {
        $lower($arg)
    };
    ([$lower:path, $lower_cond:path, $via:path], cond $arg:ident) => {
        $lower_cond($arg)
    };
    ([$lower:path, $lower_cond:path, $via:path], stage $arg:ident) => {
        $via($arg)
    };
    ([$lower:path, $lower_cond:path, $via:path], $arg:ident) => {
        $arg
    };
}

/// The forwarding methods of a wrapper impl, written as signatures: `mut` lists the `&mut self`
/// methods and `shared` the `&self` ones. Each signature names its arguments, prefixed `@stage`,
/// `@word` or `@cond` where the wrapper unwraps them, and ends `=> ` with its result kind (see
/// `forward_result`). A `mut` signature may add `, note <hook>, <primitive>`: the hook is called
/// with the wrapper and the primitive before the call is forwarded. Attributes on a signature, such
/// as `#[cfg(...)]`, carry over.
macro_rules! forward_stage {
    (
        to self.$field:ident;
        via $via:path;
        lower $lower:path, $lower_cond:path;
        lift $lift:path, $lift_cond:path;
        mut {
            $(
                $(#[$meta:meta])*
                fn $name:ident(&mut self $(, $($(@$kind:ident)? $arg:ident : $ty:ty),* )?)
                    $(-> $ret:ty)? => $result:ident $(, note $hook:path, $prim:expr)?;
            )*
        }
        shared {
            $(
                $(#[$smeta:meta])*
                fn $sname:ident(&self $(, $($(@$skind:ident)? $sarg:ident : $sty:ty),* )?)
                    $(-> $sret:ty)? => $sresult:ident;
            )*
        }
    ) => {
        $(
            $(#[$meta])*
            fn $name(&mut self $(, $($arg: $ty),*)?) $(-> $ret)? {
                $($hook(self, $prim);)?
                forward_result!(
                    $result, $lift, $lift_cond,
                    self.$field.$name($($(forward_arg!([$lower, $lower_cond, $via], $($kind)? $arg)),*)?)
                )
            }
        )*
        $(
            $(#[$smeta])*
            fn $sname(&self $(, $($sarg: $sty),*)?) $(-> $sret)? {
                forward_result!(
                    $sresult, $lift, $lift_cond,
                    self.$field.$sname($($(forward_arg!([$lower, $lower_cond, $via], $($skind)? $sarg)),*)?)
                )
            }
        )*
    };
}
