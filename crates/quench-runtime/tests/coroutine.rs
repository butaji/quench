//! Integration tests for multi-return, cross-program 100k PTC, and stackful `Cell::Coroutine`.

extern crate quench_layers;

#[path = "coroutine/programs.rs"]
mod programs;
#[path = "coroutine/support.rs"]
mod support;

use programs::{
    setup_multi_return_program, setup_nested_yield_program, setup_status_program,
    setup_try_boundary_gc_program,
};
use quench_runtime::bytecode::{Instr, KeyRule, Op, ProgramBuilder};
use quench_runtime::{CoroutineResume, CoroutineStatus};
use support::{
    PTC_DEPTH, STATUS_NORMAL, add_simple_fn, build_countdown_body, finish_driver_program, ints,
    run_bare_driver, take_pending_program,
};

#[test]
fn multi_return_zero_one_many_and_stale_clearing() {
    run_bare_driver(setup_multi_return_program(), None, |cx, args| {
        let u = cx.undefined();
        let first = cx.call_rooted(args[0], u, &[])?;
        assert_eq!(cx.last_return_count(), 3);
        assert_eq!(cx.from_exact_int64(first), Some(10));
        let extras = cx.take_extra_returns();
        assert_eq!(ints(cx, &extras), vec![Some(20), Some(30)]);
        let clear_res = cx.call_rooted(args[1], u, &[])?;
        assert_eq!(cx.from_exact_int64(clear_res), Some(99));
        assert_eq!(cx.last_return_count(), 1);
        let nc_res = cx.call_rooted(args[2], u, &[])?;
        assert_eq!(cx.from_exact_int64(nc_res), Some(99));
        assert_eq!(cx.last_return_count(), 1);
        let z = cx.call_rooted(args[3], u, &[])?;
        assert!(cx.last_return_count() == 0 && cx.take_extra_returns().is_empty() && cx.from_exact_int64(z).is_none());
        Ok(())
    });
}

#[test]
fn proper_tail_call_100k_same_program() {
    let mut b = ProgramBuilder::new(KeyRule::TypedValue, "ptc_same");
    b.reserve_function();
    let body = build_countdown_body(&mut b, "countdown", 4242);
    let f_countdown = add_simple_fn(&mut b, Some(0), 1, 1, 6, vec![], body);
    let prog = finish_driver_program(b, &[f_countdown]);
    run_bare_driver(prog, None, |cx, args| {
        let g = cx.global_object();
        let k = cx.string_rooted("countdown");
        cx.raw_set(g, k, args[0])?;
        let u = cx.undefined();
        let depth = cx.exact_int64(PTC_DEPTH);
        let out = cx.call_rooted(args[0], u, &[depth])?;
        assert_eq!(cx.from_exact_int64(out), Some(4242));
        Ok(())
    });
}

#[test]
fn proper_tail_call_100k_cross_program() {
    let mut ba = ProgramBuilder::new(KeyRule::TypedValue, "ptc_a");
    ba.reserve_function();
    let ping_body = build_countdown_body(&mut ba, "pong", 777);
    let f_ping = add_simple_fn(&mut ba, Some(0), 1, 1, 6, vec![], ping_body);
    let pa = finish_driver_program(ba, &[f_ping]);

    let mut bb = ProgramBuilder::new(KeyRule::TypedValue, "ptc_b");
    add_simple_fn(&mut bb, None, 0, 0, 2, vec![], vec![
        Instr::new(Op::MakeClosure, 0, 0, 0, 1),
        Instr::new(Op::Return, 0, 0, 0, 0),
    ]);
    let pong_body = build_countdown_body(&mut bb, "ping", 888);
    add_simple_fn(&mut bb, Some(0), 1, 1, 6, vec![], pong_body);

    run_bare_driver(pa, Some(bb.build()), |cx, args| {
        let g = cx.global_object();
        let k_ping = cx.string_rooted("ping");
        cx.raw_set(g, k_ping, args[0])?;
        let pb = take_pending_program(cx);
        let factory = cx.instantiate_program(pb)?;
        let u = cx.undefined();
        let pong = cx.call_rooted(factory, u, &[])?;
        let k_pong = cx.string_rooted("pong");
        cx.raw_set(g, k_pong, pong)?;
        let depth = cx.exact_int64(PTC_DEPTH);
        let out = cx.call_rooted(args[0], u, &[depth])?;
        assert_eq!(cx.from_exact_int64(out), Some(777));
        Ok(())
    });
}

#[test]
fn coroutine_nested_frames_and_multi_value_yield_resume() {
    run_bare_driver(setup_nested_yield_program(), None, |cx, args| {
        let co = cx.create_coroutine(args[0])?;
        assert_eq!(cx.coroutine_status(co)?, CoroutineStatus::Suspended);
        let a5 = cx.exact_int64(5);
        let CoroutineResume::Yielded(vals) = cx.resume_coroutine(co, &[a5])? else { panic!("expected yield"); };
        assert_eq!(ints(cx, &vals), vec![Some(11), Some(22), Some(33)]);
        assert_eq!(cx.coroutine_status(co)?, CoroutineStatus::Suspended);
        let (a44, a55) = (cx.exact_int64(44), cx.exact_int64(55));
        let CoroutineResume::Returned(vals) = cx.resume_coroutine(co, &[a44, a55])? else { panic!("expected return"); };
        assert_eq!(ints(cx, &vals), vec![Some(114)]);
        assert_eq!(cx.coroutine_status(co)?, CoroutineStatus::Dead);
        assert!(cx.resume_coroutine(co, &[]).is_err());
        Ok(())
    });
}

#[test]
fn coroutine_return_yield_and_nested_status_transitions() {
    run_bare_driver(setup_status_program(), None, |cx, args| {
        for &fn_cl in &[args[0], args[1]] {
            let co = cx.create_coroutine(fn_cl)?;
            let CoroutineResume::Yielded(v) = cx.resume_coroutine(co, &[])? else { panic!("expected yield"); };
            assert_eq!(cx.from_exact_int64(v[0]), Some(7));
            let (a88, a99) = (cx.exact_int64(88), cx.exact_int64(99));
            let CoroutineResume::Returned(vals) = cx.resume_coroutine(co, &[a88, a99])? else { panic!("expected return"); };
            assert_eq!(ints(cx, &vals), vec![Some(88), Some(99)]);
        }
        let parent = cx.create_coroutine(args[2])?;
        let CoroutineResume::Returned(vals) = cx.resume_coroutine(parent, &[parent])? else { panic!("expected normal status"); };
        assert_eq!(cx.from_exact_int64(vals[0]), Some(STATUS_NORMAL));
        assert_eq!(cx.coroutine_status(parent)?, CoroutineStatus::Dead);
        Ok(())
    });
}

#[test]
fn coroutine_try_catch_and_host_boundary_and_gc() {
    run_bare_driver(setup_try_boundary_gc_program(), None, |cx, args| {
        let co_try = cx.create_coroutine(args[0])?;
        let CoroutineResume::Yielded(v) = cx.resume_coroutine(co_try, &[])? else { panic!("expected yield"); };
        assert_eq!(cx.from_exact_int64(v[0]), Some(5));
        let CoroutineResume::Returned(vals) = cx.resume_coroutine(co_try, &[])? else { panic!("expected caught return"); };
        assert_eq!(cx.string_text(vals[0])?.as_deref(), Some("boom"));
        assert!(cx.yield_coroutine(&[]).is_err());
        let co_bad = cx.create_coroutine(args[1])?;
        assert!(cx.resume_coroutine(co_bad, &[]).is_err());
        assert_eq!(cx.coroutine_status(co_bad)?, CoroutineStatus::Dead);
        let co_gc = cx.create_coroutine(args[2])?;
        assert!(matches!(cx.resume_coroutine(co_gc, &[])?, CoroutineResume::Yielded(_)));
        cx.collect()?;
        let CoroutineResume::Returned(vals) = cx.resume_coroutine(co_gc, &[])? else { panic!("expected gc object"); };
        let k_alive = cx.string_rooted("alive");
        let alive_val = cx.raw_get(vals[0], k_alive);
        assert_eq!(cx.from_exact_int64(alive_val), Some(9001));
        Ok(())
    });
}
