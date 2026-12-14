//! `miss_projection!`: the one template every miss handler is declared from, its step chain, and
//! the fallback and carry rules its arms share.

/// A miss projected from its declaration, the one template for this shape. The optional prologue
/// `let`s bind what the test reads, before it runs, with the handler's own identifiers. The test
/// either continues past the record or takes the fallback: the general step, or `else sibling!(h)`.
/// A bool test (`=> $test`) carries the accumulator it had; `=> let Some(v) = $test` writes `v` to the
/// record's result register and continues, carrying it as the accumulator when `, carry` is named;
/// `=> let Some(v) = $test, return LEAF` completes the activation with `v` (`lane_return_value!`)
/// instead; `=> let Some(r) = $test, resume` continues as the `Resumed` the test answers (`resume!`).
/// Every miss of this shape is one declaration, so the miss tables name the handler alone.
///
/// `=> enter FORM, TARGET = RESOLVE [, else sibling!(H)]` resolves the target, then enters it by `enter_resolved`
/// (its `None` takes the fallback too). `=> exit REASON [, when TEST]` leaves the lane by `exit`, where TEST holds.
///
/// A leading `@lane`, `@return` or `@view` names the definer that defines the handler (`lane_handler!`,
/// `return_handler!`, `view_handler!`); without one it is `script_handler!`. A `@raw` after the definer
/// makes the fallback continue with the raw view rather than `Carried::script_in` of it; `@script` makes it `Carried::script`.
/// `=> requicken ROW, RULE [, when TEST]` switches the record to ROW (when TEST holds), then takes the
/// general step; `=> refresh PAT = TEST, hold HOLD [, else sibling!(H)]` writes the hint HOLD makes from what
/// TEST's `PAT` binds, then takes the general step (or `H` where TEST misses). `=> let Some(v) = $test, carry,
/// then { … }` runs the statements after the test succeeds, before the result is written.
/// `chain [ step; …; final ]` declares a handler as a composition of steps, each peeled by `@chain`:
/// `when TEST => sibling!(H)`, `when TEST => requicken ROW, RULE then exit|resume|sibling!(H)`,
/// `when TEST => exit [REASON]`, `let PAT = EXPR;`, `let PAT = step EXPR;` (a named helper's result),
/// `step EXPR;` (its result discarded), `let PAT = EXPR, else sibling!(H)|exit|general`. A `let` with `step`
/// binds the helper's result; a `requicken … then exit` leaves the lane at the record, `then resume` takes the
/// general step, `then sibling!(H)` dispatches H. Finals: `enter FORM, TARGET`, `resume EXPR`, `next EXPR`
/// (writes the result and carries it), `sibling!(H)`, `exit [REASON]` (the record's lane exit, or REASON),
/// `general`. The `exit` of a `let … else` and `when` is `LaneExit::At` of the record.
macro_rules! miss_projection {
    // A handler that resolves its target and enters it (`enter_resolved`): the fallback where the target does not
    // resolve or the form declines it, else the form's own result.
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => enter $($decl:tt)+) => {
        miss_projection!(@define script_handler script_in; $(#[$meta])* $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) $(let $pro = $init;)* => enter $($decl)+);
    };
    (@define $definer:ident $carry:ident; $(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => enter $form:expr, $target:pat = $resolve:expr $(, else sibling!($sibling:ident))?) => {
        $definer! {
            $(#[$meta])*
            $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) {
                $(let $pro = $init;)*
                let Some($target) = $resolve else {
                    miss_fallback!($cx, $r, $ip, $view, $carry $(, $sibling)?)
                };
                match enter_resolved($cx, $r, $ip, $i, $target, $form) {
                    Some(resumed) => resume!($cx, resumed),
                    None => miss_fallback!($cx, $r, $ip, $view, $carry $(, $sibling)?),
                }
            }
        }
    };
    // A handler that leaves the lane by `$reason` (`exit`), or by it where `$test` holds, else takes the general step.
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => exit $reason:expr) => {
        miss_projection!(@define script_handler script_in; $(#[$meta])* $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) $(let $pro = $init;)* => exit $reason);
    };
    (@define $definer:ident $carry:ident; $(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => exit $reason:expr) => {
        $definer! {
            $(#[$meta])*
            $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) {
                $(let $pro = $init;)*
                exit($cx, $reason)
            }
        }
    };
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => exit $reason:expr, when $test:expr) => {
        miss_projection!(@define script_handler script_in; $(#[$meta])* $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) $(let $pro = $init;)* => exit $reason, when $test);
    };
    (@define $definer:ident $carry:ident; $(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => exit $reason:expr, when $test:expr) => {
        $definer! {
            $(#[$meta])*
            $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) {
                $(let $pro = $init;)*
                if $test {
                    return exit($cx, $reason);
                }
                miss_fallback!($cx, $r, $ip, $view, $carry)
            }
        }
    };
    // `chain [ step; …; final ]`: the body is a composition of declared steps, peeled one at a time by `@chain`.
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) chain [$($steps:tt)*]) => {
        miss_projection!(@define script_handler script_in; $(#[$meta])* $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) chain [$($steps)*]);
    };
    (@define $definer:ident $carry:ident; $(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) chain [$($steps:tt)*]) => {
        $definer! {
            $(#[$meta])*
            $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) {
                miss_projection!(@chain [$cx $r $ip $i $view $carry] $($steps)*)
            }
        }
    };
    // Steps. Each falls through to the rest of the chain, or ends the record where it fires.
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] when $test:expr => sibling!($h:expr) ; $($rest:tt)+) => {{
        if $test {
            sibling!($h, $r, $ip, carried_view!($carry, $cx, $view));
        }
        miss_projection!(@chain [$cx $r $ip $i $view $carry] $($rest)+)
    }};
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] when $test:expr => requicken $row:expr, rewrite::Rule::$rule:ident then exit ; $($rest:tt)+) => {{
        if $test {
            requicken($cx, $ip, $row, rewrite::Rule::$rule);
            return exit($cx, LaneExit::At(($ip) as usize));
        }
        miss_projection!(@chain [$cx $r $ip $i $view $carry] $($rest)+)
    }};
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] when $test:expr => requicken $row:expr, rewrite::Rule::$rule:ident then resume ; $($rest:tt)+) => {{
        if $test {
            requicken($cx, $ip, $row, rewrite::Rule::$rule);
            miss_fallback!($cx, $r, $ip, $view, $carry);
        }
        miss_projection!(@chain [$cx $r $ip $i $view $carry] $($rest)+)
    }};
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] when $test:expr => requicken $row:expr, rewrite::Rule::$rule:ident then sibling!($h:expr) ; $($rest:tt)+) => {{
        if $test {
            requicken($cx, $ip, $row, rewrite::Rule::$rule);
            sibling!($h, $r, $ip, carried_view!($carry, $cx, $view));
        }
        miss_projection!(@chain [$cx $r $ip $i $view $carry] $($rest)+)
    }};
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] when $test:expr => exit ; $($rest:tt)+) => {{
        if $test {
            return exit($cx, LaneExit::At(($ip) as usize));
        }
        miss_projection!(@chain [$cx $r $ip $i $view $carry] $($rest)+)
    }};
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] when $test:expr => exit $reason:expr ; $($rest:tt)+) => {{
        if $test {
            return exit($cx, $reason);
        }
        miss_projection!(@chain [$cx $r $ip $i $view $carry] $($rest)+)
    }};
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] let $pat:pat = step $call:expr ; $($rest:tt)+) => {{
        let $pat = $call;
        miss_projection!(@chain [$cx $r $ip $i $view $carry] $($rest)+)
    }};
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] let $pat:pat = $init:expr, else sibling!($h:expr) ; $($rest:tt)+) => {{
        let $pat = $init else {
            sibling!($h, $r, $ip, carried_view!($carry, $cx, $view))
        };
        miss_projection!(@chain [$cx $r $ip $i $view $carry] $($rest)+)
    }};
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] let $pat:pat = $init:expr, else exit ; $($rest:tt)+) => {{
        let $pat = $init else {
            return exit($cx, LaneExit::At(($ip) as usize))
        };
        miss_projection!(@chain [$cx $r $ip $i $view $carry] $($rest)+)
    }};
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] let $pat:pat = $init:expr, else general ; $($rest:tt)+) => {{
        let $pat = $init else {
            miss_fallback!($cx, $r, $ip, $view, $carry)
        };
        miss_projection!(@chain [$cx $r $ip $i $view $carry] $($rest)+)
    }};
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] let $pat:pat = $init:expr ; $($rest:tt)+) => {{
        let $pat = $init;
        miss_projection!(@chain [$cx $r $ip $i $view $carry] $($rest)+)
    }};
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] step $call:expr ; $($rest:tt)+) => {{
        $call;
        miss_projection!(@chain [$cx $r $ip $i $view $carry] $($rest)+)
    }};
    // Finals. The record's last step: a continuation, a resumption, a write, or a leave.
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] enter $form:expr, $target:ident) => {
        match enter_resolved($cx, $r, $ip, $i, $target, $form) {
            Some(resumed) => resume!($cx, resumed),
            None => miss_fallback!($cx, $r, $ip, $view, $carry),
        }
    };
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] resume $value:expr) => {
        resume!($cx, $value)
    };
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] next $value:expr) => {
        produce!($cx, $r, $ip, $i.a, $value, carried_view!($carry, $cx, $view))
    };
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] sibling!($h:expr)) => {
        sibling!($h, $r, $ip, carried_view!($carry, $cx, $view))
    };
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] exit) => {
        exit($cx, LaneExit::At(($ip) as usize))
    };
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] exit $reason:expr) => {
        exit($cx, $reason)
    };
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] general) => {
        miss_fallback!($cx, $r, $ip, $view, $carry)
    };
    (@lane @raw $($decl:tt)*) => { miss_projection!(@define lane_handler raw; $($decl)*) };
    (@lane @script $($decl:tt)*) => { miss_projection!(@define lane_handler script; $($decl)*) };
    (@lane $($decl:tt)*) => { miss_projection!(@define lane_handler script_in; $($decl)*) };
    (@return @raw $($decl:tt)*) => { miss_projection!(@define return_handler raw; $($decl)*) };
    (@return @script $($decl:tt)*) => { miss_projection!(@define return_handler script; $($decl)*) };
    (@return $($decl:tt)*) => { miss_projection!(@define return_handler script_in; $($decl)*) };
    (@view @raw $($decl:tt)*) => { miss_projection!(@define view_handler raw; $($decl)*) };
    (@view @script $($decl:tt)*) => { miss_projection!(@define view_handler script; $($decl)*) };
    (@view $($decl:tt)*) => { miss_projection!(@define view_handler script_in; $($decl)*) };
    (@raw $($decl:tt)*) => { miss_projection!(@define script_handler raw; $($decl)*) };
    (@script $($decl:tt)*) => { miss_projection!(@define script_handler script; $($decl)*) };
    (@define $definer:ident $carry:ident; $(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => let Some($value:ident) = $test:expr, carry $(, else sibling!($sibling:ident))?) => {
        $definer! {
            $(#[$meta])*
            $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) {
                $(let $pro = $init;)*
                if let Some($value) = $test {
                    $r.set($i.a, $value);
                    next!($cx, $r, following($ip), Carried { acc: Slot::of($value), ..Carried::script_in($cx, $view) })
                }
                miss_fallback!($cx, $r, $ip, $view, $carry $(, $sibling)?)
            }
        }
    };
    (@define $definer:ident $carry:ident; $(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => let Some($value:ident) = $test:expr, resume $(, else sibling!($sibling:ident))?) => {
        $definer! {
            $(#[$meta])*
            $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) {
                $(let $pro = $init;)*
                if let Some($value) = $test {
                    resume!($cx, $value)
                }
                miss_fallback!($cx, $r, $ip, $view, $carry $(, $sibling)?)
            }
        }
    };
    (@define $definer:ident $carry:ident; $(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => let Some($value:ident) = $test:expr $(, else sibling!($sibling:ident))?) => {
        $definer! {
            $(#[$meta])*
            $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) {
                $(let $pro = $init;)*
                if let Some($value) = $test {
                    $r.set($i.a, $value);
                    next!($cx, $r, following($ip), Carried::script_in($cx, $view))
                }
                miss_fallback!($cx, $r, $ip, $view, $carry $(, $sibling)?)
            }
        }
    };
    (@define $definer:ident $carry:ident; $(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => let Some($value:ident) = $test:expr, return $leaf:expr) => {
        $definer! {
            $(#[$meta])*
            $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) {
                $(let $pro = $init;)*
                if let Some($value) = $test {
                    lane_return_value!($cx, $ip, $value, $leaf)
                }
                miss_fallback!($cx, $r, $ip, $view, $carry)
            }
        }
    };
    (@define $definer:ident $carry:ident; $(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => $test:expr $(, else sibling!($sibling:ident))?) => {
        $definer! {
            $(#[$meta])*
            $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) {
                $(let $pro = $init;)*
                if $test {
                    next!($cx, $r, following($ip), Carried::script_in($cx, $view))
                }
                miss_fallback!($cx, $r, $ip, $view, $carry $(, $sibling)?)
            }
        }
    };
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => let Some($value:ident) = $test:expr, carry, then { $($after:tt)* }) => {
        script_handler! {
            $(#[$meta])*
            $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) {
                $(let $pro = $init;)*
                if let Some($value) = $test {
                    $($after)*
                    $r.set($i.a, $value);
                    next!($cx, $r, following($ip), Carried { acc: Slot::of($value), ..Carried::script_in($cx, $view) })
                }
                miss_fallback!($cx, $r, $ip, $view, script_in)
            }
        }
    };
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => requicken $row:expr, $rule:expr) => {
        script_handler! {
            $(#[$meta])*
            $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) {
                $(let $pro = $init;)*
                requicken($cx, $ip, $row, $rule);
                miss_fallback!($cx, $r, $ip, $view, script_in)
            }
        }
    };
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => requicken $row:expr, $rule:expr, when $test:expr) => {
        script_handler! {
            $(#[$meta])*
            $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) {
                $(let $pro = $init;)*
                if $test {
                    requicken($cx, $ip, $row, $rule);
                }
                miss_fallback!($cx, $r, $ip, $view, script_in)
            }
        }
    };
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => refresh $value:pat = $test:expr, hold $hold:expr) => {
        script_handler! {
            $(#[$meta])*
            $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) {
                $(let $pro = $init;)*
                if let $value = $test {
                    $hold;
                    resume!($cx, general_step($cx, $r, $ip, Carried::script_in($cx, $view)))
                }
                miss_fallback!($cx, $r, $ip, $view, script_in)
            }
        }
    };
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => refresh $value:pat = $test:expr, hold $hold:expr, else sibling!($sibling:expr)) => {
        script_handler! {
            $(#[$meta])*
            $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) {
                $(let $pro = $init;)*
                if let $value = $test {
                    $hold;
                    resume!($cx, general_step($cx, $r, $ip, Carried::script_in($cx, $view)))
                }
                sibling!($sibling, $r, $ip, Carried::script_in($cx, $view))
            }
        }
    };
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => let Some($value:ident) = $test:expr, carry $(, else sibling!($sibling:ident))?) => {
        miss_projection!(@define script_handler script_in; $(#[$meta])* $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) $(let $pro = $init;)* => let Some($value) = $test, carry $(, else sibling!($sibling))?);
    };
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => let Some($value:ident) = $test:expr $(, else sibling!($sibling:ident))?) => {
        miss_projection!(@define script_handler script_in; $(#[$meta])* $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) $(let $pro = $init;)* => let Some($value) = $test $(, else sibling!($sibling))?);
    };
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => let Some($value:ident) = $test:expr, return $leaf:expr) => {
        miss_projection!(@define script_handler script_in; $(#[$meta])* $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) $(let $pro = $init;)* => let Some($value) = $test, return $leaf);
    };
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $(let $pro:pat = $init:expr;)* => $test:expr $(, else sibling!($sibling:ident))?) => {
        miss_projection!(@define script_handler script_in; $(#[$meta])* $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) $(let $pro = $init;)* => $test $(, else sibling!($sibling))?);
    };
}

/// The fallback of a `miss_projection!`: the general step, or the sibling handler its declaration names,
/// continuing with the view `carried_view!` gives for its carry.
macro_rules! miss_fallback {
    ($cx:ident, $r:ident, $ip:ident, $view:ident, $carry:ident) => {
        resume!($cx, general_step($cx, $r, $ip, carried_view!($carry, $cx, $view)))
    };
    ($cx:ident, $r:ident, $ip:ident, $view:ident, $carry:ident, $sibling:ident) => {
        sibling!($sibling, $r, $ip, carried_view!($carry, $cx, $view))
    };
}

/// The view a `miss_projection!` fallback continues with: its raw view, `Carried::script` of the run, or `Carried::script_in` of it.
macro_rules! carried_view {
    (script, $cx:ident, $view:ident) => {
        Carried::script($cx)
    };
    (raw, $cx:ident, $view:ident) => {
        $view
    };
    (script_in, $cx:ident, $view:ident) => {
        Carried::script_in($cx, $view)
    };
}
