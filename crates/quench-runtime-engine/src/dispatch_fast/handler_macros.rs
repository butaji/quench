//! Handler macros: the definitions that generate lane, script and sharded handlers.

/// Continue with the handler of the record at `ip`.
#[cfg(quench_lane_tail_calls)]
macro_rules! next {
    ($cx:expr, $r:expr, $ip:expr, $view:expr) => {{
        let ip: Ip = $ip;
        let view: Carried = $view;
        let _ = $cx;
        become handler(ip)(
            $r,
            ip,
            view.memory.bytes,
            view.memory.reach,
            view.integers,
            view.acc,
        );
    }};
}

#[cfg(not(quench_lane_tail_calls))]
macro_rules! next {
    ($cx:expr, $r:expr, $ip:expr, $view:expr) => {{
        let ip: Ip = $ip;
        let _ = ($cx, $r, $view);
        return ip;
    }};
}

/// Runs `handler` for the record at `ip` as a sibling call: the calling handler's fast path
/// then keeps no state across a slow path that needs more registers.
#[cfg(quench_lane_tail_calls)]
macro_rules! sibling {
    ($handler:expr, $r:expr, $ip:expr, $view:expr) => {{
        let view: Carried = $view;
        become $handler(
            $r,
            $ip,
            view.memory.bytes,
            view.memory.reach,
            view.integers,
            view.acc,
        );
    }};
}

#[cfg(not(quench_lane_tail_calls))]
macro_rules! sibling {
    ($handler:expr, $r:expr, $ip:expr, $view:expr) => {{
        let view: Carried = $view;
        return $handler(
            $r,
            $ip,
            view.memory.bytes,
            view.memory.reach,
            view.integers,
            view.acc,
        );
    }};
}

/// Continue as `complete_activation_in_lane` resumed.
macro_rules! resume {
    ($cx:expr, $resumed:expr) => {{
        match $resumed {
            Resumed::At(registers, next, view) => next!($cx, registers, next, view),
            Resumed::Exit(next) => return next,
        }
    }};
}

/// Continue as a comparison jump's `edge` says: the target through `take_jump`, whose backward
/// poll every jump shares, or the record after it.
macro_rules! jump_on_edge {
    ($cx:expr, $r:expr, $ip:expr, $backward:expr, $edge:expr) => {
        jump_on_edge!($cx, $r, $ip, $backward, $edge, Carried::script($cx))
    };
    ($cx:expr, $r:expr, $ip:expr, $backward:expr, $edge:expr, $carried:expr) => {{
        match $edge {
            quench_runtime::staged::Edge::Target => {
                resume!($cx, take_jump($cx, $r, $ip, $backward, $carried, None))
            }
            quench_runtime::staged::Edge::Following => next!($cx, $r, following($ip), $carried),
            quench_runtime::staged::Edge::Entry(_) => {
                unreachable!("a comparison jump takes no table entry")
            }
            quench_runtime::staged::Edge::Leave => {
                unreachable!("a comparison jump leaves no lane run")
            }
            quench_runtime::staged::Edge::Transfer => {
                unreachable!("a comparison jump transfers no control")
            }
        }
    }};
}

/// Define a handler with the shared signature. `$i` is the record and
/// `$view` the current memory view.
macro_rules! lane_handler {
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $body:block) => {
        lane_handler!(@define bytes [context_in_lane()] $(#[$meta])* $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) $body);
    };
    (@define $bytes:ident [$context:expr] $(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $body:block) => {
        $(#[$meta])*
        #[allow(unused_variables)]
        $vis extern "rust-preserve-none" fn $name<$(const $param: $ty),*>(
            $r: Registers,
            $ip: Ip,
            $bytes: *mut u8,
            reach: Slot<isize>,
            integers: quench_runtime::value::IntegerEncoding,
            acc: Slot<Value>,
        ) -> Ip {
            let $cx: *mut LaneContext = $context;
            let $view = Carried {
                memory: MemoryView { bytes: $bytes, reach },
                integers,
                acc,
            };
            // SAFETY: the lane only dispatches records of the running view.
            let $i = unsafe { &*$ip };
            $body
        }
    };
}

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
/// makes the fallback continue with the raw view rather than `Carried::script_in` of it.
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
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] when $test:expr => requicken $row:expr, $($rule:tt)+ then exit ; $($rest:tt)+) => {{
        if $test {
            requicken($cx, $ip, $row, $($rule)+);
            return exit($cx, LaneExit::At(($ip) as usize));
        }
        miss_projection!(@chain [$cx $r $ip $i $view $carry] $($rest)+)
    }};
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] when $test:expr => requicken $row:expr, $($rule:tt)+ then resume ; $($rest:tt)+) => {{
        if $test {
            requicken($cx, $ip, $row, $($rule)+);
            miss_fallback!($cx, $r, $ip, $view, $carry);
        }
        miss_projection!(@chain [$cx $r $ip $i $view $carry] $($rest)+)
    }};
    (@chain [$cx:ident $r:ident $ip:ident $i:ident $view:ident $carry:ident] when $test:expr => requicken $row:expr, $($rule:tt)+ then sibling!($h:expr) ; $($rest:tt)+) => {{
        if $test {
            requicken($cx, $ip, $row, $($rule)+);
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
    (@lane $($decl:tt)*) => { miss_projection!(@define lane_handler script_in; $($decl)*) };
    (@return @raw $($decl:tt)*) => { miss_projection!(@define return_handler raw; $($decl)*) };
    (@return $($decl:tt)*) => { miss_projection!(@define return_handler script_in; $($decl)*) };
    (@view @raw $($decl:tt)*) => { miss_projection!(@define view_handler raw; $($decl)*) };
    (@view $($decl:tt)*) => { miss_projection!(@define view_handler script_in; $($decl)*) };
    (@raw $($decl:tt)*) => { miss_projection!(@define script_handler raw; $($decl)*) };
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

/// The view a `miss_projection!` fallback continues with: its raw view, or `Carried::script_in` of it.
macro_rules! carried_view {
    (raw, $cx:ident, $view:ident) => {
        $view
    };
    (script_in, $cx:ident, $view:ident) => {
        Carried::script_in($cx, $view)
    };
}

/// `lane_handler!` for a handler only JavaScript views dispatch: the run's context comes
/// from the carried view (`MemoryView::script`) rather than the thread-local load.
macro_rules! script_handler {
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $body:block) => {
        lane_handler!(@define bytes [{
            let cx: *mut LaneContext = bytes.cast();
            debug_assert_eq!(cx, context_in_lane(), "a JavaScript view carries its context");
            cx
        }] $(#[$meta])* $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) $body);
    };
}

/// `lane_handler!` for a handler whose records a Wasm view also dispatches: the prologue takes
/// the view's bytes (`MemoryView::script` makes them the lane context) and the body reads the
/// thread's where its record is a Wasm one (`thread_context_row`).
macro_rules! view_handler {
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $body:block) => {
        lane_handler!(@define bytes [{ bytes.cast::<LaneContext>() }] $(#[$meta])* $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) $body);
    };
}

/// Shards partition identical handler definitions into LLVM units. Metadata
/// checking needs one body per family, but still checks the full selector table.
macro_rules! handler_modules {
    ($vis:vis [$first:ident $($rest:ident)*] $body:tt) => {
        $vis mod $first $body
        $(
            #[cfg(not(quench_check))]
            $vis mod $rest $body
            #[cfg(quench_check)]
            $vis use self::$first as $rest;
        )*
    };
}

/// The module names are part of the trained link order. One declaration drives
/// the shard type, ordinary rows and generated rows in exactly the same order.
macro_rules! row_shards {
    ($emit:ident $($input:tt)*) => {
        $emit! { @all [
            s0 generated_rows_0 s1 generated_rows_1 s2 generated_rows_2 s3 generated_rows_3
            s4 generated_rows_4 s5 generated_rows_5 s6 generated_rows_6 s7 generated_rows_7
            s8 generated_rows_8 s9 generated_rows_9 s10 generated_rows_10 s11 generated_rows_11
            s12 generated_rows_12 s13 generated_rows_13 s14 generated_rows_14 s15 generated_rows_15
            s16 generated_rows_16 s17 generated_rows_17 s18 generated_rows_18 s19 generated_rows_19
            s20 generated_rows_20 s21 generated_rows_21 s22 generated_rows_22 s23 generated_rows_23
            s24 generated_rows_24 s25 generated_rows_25 s26 generated_rows_26 s27 generated_rows_27
            s28 generated_rows_28 s29 generated_rows_29 s30 generated_rows_30 s31 generated_rows_31
            s32 generated_rows_32 s33 generated_rows_33 s34 generated_rows_34 s35 generated_rows_35
            s36 generated_rows_36 s37 generated_rows_37 s38 generated_rows_38 s39 generated_rows_39
        ] $($input)* }
    };
}

/// Constant evaluation only needs the selected function pointer. Building an
/// array of all the generic instances makes rustc evaluate every address.
macro_rules! select_handler {
    ($choice:expr, [$($key:ident $module:ident)*], $path:tt $name:ident $params:tt) => {
        match $choice {
            $(crate::dispatch_fast::RowShard::$key => select_handler!(@instance $path $module $name $params)),*
        }
    };
    (@instance [$($path:ident)*] $module:ident $name:ident [$($param:ident),*]) => {
        $($path::)*$module::$name::<$($param),*>
    };
}

/// `lane_handler!` (or `script_handler!`, `$kind`) for a handler with many const instances: rustc keeps all
/// instances of one generic function in its module's codegen unit, so the body is defined in `ROW_SHARDS` shard modules
/// (`$mods::s*`), a run of them per staged step family (`row_shard`), and `$handler::<..>()` names the instance of the shard its parameters pick, as
/// `generated_row_handler` does. Only constant evaluation may call `$handler` (a compiled call would name every
/// shard's instance), so a use names it through its call-site macro (`protocol_row!` and the rest).
macro_rules! sharded_handler {
    (@mods $mods:ident [$($shard:ident)*] $item:tt) => {
        #[allow(non_snake_case)]
        pub(crate) mod $mods {
            handler_modules!(pub(crate) [$($shard)*] {
                #[allow(unused_imports)]
                use super::super::*;
                sharded_handler!(@item $item);
            });
        }
    };
    (@item { $($item:tt)* }) => { $($item)* };
    (@all [$($shard:ident $generated:ident)*] $kind:ident, $mods:ident, $handler:ident, [$($op:ident),+]; $(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($($arg:ident),*) $body:block) => {
        sharded_handler!(@mods $mods [$($shard)*] { $kind! { $(#[$meta])* pub(crate) fn $name<$($param: $ty),*>($($arg),*) $body } });
        $vis const fn $handler<$(const $param: $ty),*>() -> Handler {
            select_handler!(crate::dispatch_fast::row_shard(&[$($op),+], &[$($param as u64),*]),
                [$($shard $shard)*], [$mods] $name [$($param),*])
        }
    };
    ($($handler:tt)*) => { row_shards!(sharded_handler $($handler)*); };
}

/// `lane_handler!` for a return record of any view that has a leaf form
/// (`LaneView::specialize_leaf_returns`): a leaf's records are JavaScript, so its form takes
/// the context as `script_handler!` does, and only the others load it.
macro_rules! return_handler {
    ($(#[$meta:meta])* $vis:vis fn $name:ident<$($param:ident: $ty:ty),*>($cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) $body:block) => {
        lane_handler!(@define bytes [if LEAF == NOT_LEAF {
            context_in_lane()
        } else {
            let cx: *mut LaneContext = bytes.cast();
            debug_assert_eq!(cx, context_in_lane(), "a JavaScript view carries its context");
            cx
        }] $(#[$meta])* $vis fn $name<$($param: $ty),*>($cx, $r, $ip, $i, $view) $body);
    };
}

/// Write an accumulator producer's result and continue with it carried.
macro_rules! produce {
    ($cx:expr, $r:expr, $ip:expr, $register:expr, $value:expr, $view:expr) => {{
        let value: Value = $value;
        $r.set($register, value);
        next!(
            $cx,
            $r,
            following($ip),
            Carried {
                acc: Slot::of(value),
                ..$view
            }
        )
    }};
}

/// Every generated own-field read: `$each!(site)` for each site, `this` and register alike.
macro_rules! own_sites {
    ($each:ident) => {
        [
            $each!(own_site(true, 0)),
            $each!(own_site(false, 0)),
            $each!(own_site(true, 1)),
            $each!(own_site(false, 1)),
            $each!(own_site(true, 2)),
            $each!(own_site(false, 2)),
            $each!(own_site(true, 3)),
            $each!(own_site(false, 3)),
            $each!(own_site(true, 4)),
            $each!(own_site(false, 4)),
            $each!(own_site(true, 5)),
            $each!(own_site(false, 5)),
            $each!(own_site(true, 6)),
            $each!(own_site(false, 6)),
            $each!(own_site(true, 7)),
            $each!(own_site(false, 7)),
            $each!(own_site(true, 8)),
            $each!(own_site(false, 8)),
        ]
    };
}

/// The header record's own handler at `header`, as the interpreter runs it: the one `site`
/// holds while it holds the record (`loop_header_miss`), which the backward jump thus does
/// not try again.
macro_rules! lane_at_header {
    ($cx:expr, $r:expr, $header:expr, $site:expr) => {{
        let held = $site.header_row.get();
        // No row, or a retired site's (`RETIRED_HEADER`): no record to run.
        if held.kind() == RowKind::NONE || held.kind() == RETIRED_HEADER.kind() {
            next!($cx, $r, $header, Carried::script($cx))
        }
        sibling!(held.dispatch(), $r, $header, Carried::script($cx))
    }};
}

/// Continues the lane as a loop site's attempt says, or falls through where it declined.
macro_rules! lane_attempt {
    ($cx:expr, $r:expr, $attempt:expr) => {
        match $attempt {
            LoopAttempt::Declined => {}
            LoopAttempt::At(next) => next!($cx, $r, next, Carried::script($cx)),
            LoopAttempt::Leave(next) => return next,
            LoopAttempt::Resumed(resumed) => resume!($cx, resumed),
            LoopAttempt::Carry(registers, next, carried) => next!($cx, registers, next, carried),
        }
    };
}
