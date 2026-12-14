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

macro_rules! table_row {
    ($backward:literal, $acc:expr, $row:literal) => {
        [
            handler_for::<{ $row * TABLE_ROW }, $backward, { $acc }>(),
            handler_for::<{ $row * TABLE_ROW + 1 }, $backward, { $acc }>(),
            handler_for::<{ $row * TABLE_ROW + 2 }, $backward, { $acc }>(),
            handler_for::<{ $row * TABLE_ROW + 3 }, $backward, { $acc }>(),
            handler_for::<{ $row * TABLE_ROW + 4 }, $backward, { $acc }>(),
            handler_for::<{ $row * TABLE_ROW + 5 }, $backward, { $acc }>(),
            handler_for::<{ $row * TABLE_ROW + 6 }, $backward, { $acc }>(),
            handler_for::<{ $row * TABLE_ROW + 7 }, $backward, { $acc }>(),
            handler_for::<{ $row * TABLE_ROW + 8 }, $backward, { $acc }>(),
            handler_for::<{ $row * TABLE_ROW + 9 }, $backward, { $acc }>(),
            handler_for::<{ $row * TABLE_ROW + 10 }, $backward, { $acc }>(),
            handler_for::<{ $row * TABLE_ROW + 11 }, $backward, { $acc }>(),
            handler_for::<{ $row * TABLE_ROW + 12 }, $backward, { $acc }>(),
            handler_for::<{ $row * TABLE_ROW + 13 }, $backward, { $acc }>(),
            handler_for::<{ $row * TABLE_ROW + 14 }, $backward, { $acc }>(),
            handler_for::<{ $row * TABLE_ROW + 15 }, $backward, { $acc }>(),
        ]
    };
}

macro_rules! lane_table {
    ($backward:literal, $acc:expr) => {
        flatten_rows([
            table_row!($backward, $acc, 0),
            table_row!($backward, $acc, 1),
            table_row!($backward, $acc, 2),
            table_row!($backward, $acc, 3),
            table_row!($backward, $acc, 4),
            table_row!($backward, $acc, 5),
            table_row!($backward, $acc, 6),
            table_row!($backward, $acc, 7),
            table_row!($backward, $acc, 8),
            table_row!($backward, $acc, 9),
            table_row!($backward, $acc, 10),
            table_row!($backward, $acc, 11),
            table_row!($backward, $acc, 12),
            table_row!($backward, $acc, 13),
            table_row!($backward, $acc, 14),
            table_row!($backward, $acc, 15),
            table_row!($backward, $acc, 16),
            table_row!($backward, $acc, 17),
            table_row!($backward, $acc, 18),
        ])
    };
}

/// The twelve forms of a back edge's target run, in the order: no prefix, then each
/// `FUSED_TARGET_PREFIX_ROWS` row; each with each `FUSED_TARGET_ROWS` test. `$form` takes the
/// leading const arguments (a pair's `A` and `B`), then `PREFIX` and `TEST`.
macro_rules! target_forms {
    ($form:ident $(, $arg:tt)*) => {
        [
            $form::<$($arg,)* { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::FUSED_TARGET_ROWS[0] }>(),
            $form::<$($arg,)* { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::FUSED_TARGET_ROWS[1] }>(),
            $form::<$($arg,)* { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::FUSED_TARGET_ROWS[2] }>(),
            $form::<$($arg,)* { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[0] }, { quench_runtime::staged::FUSED_TARGET_ROWS[0] }>(),
            $form::<$($arg,)* { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[0] }, { quench_runtime::staged::FUSED_TARGET_ROWS[1] }>(),
            $form::<$($arg,)* { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[0] }, { quench_runtime::staged::FUSED_TARGET_ROWS[2] }>(),
            $form::<$($arg,)* { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[1] }, { quench_runtime::staged::FUSED_TARGET_ROWS[0] }>(),
            $form::<$($arg,)* { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[1] }, { quench_runtime::staged::FUSED_TARGET_ROWS[1] }>(),
            $form::<$($arg,)* { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[1] }, { quench_runtime::staged::FUSED_TARGET_ROWS[2] }>(),
            $form::<$($arg,)* { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[2] }, { quench_runtime::staged::FUSED_TARGET_ROWS[0] }>(),
            $form::<$($arg,)* { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[2] }, { quench_runtime::staged::FUSED_TARGET_ROWS[1] }>(),
            $form::<$($arg,)* { quench_runtime::staged::FUSED_TARGET_PREFIX_ROWS[2] }, { quench_runtime::staged::FUSED_TARGET_ROWS[2] }>(),
        ]
    };
}
