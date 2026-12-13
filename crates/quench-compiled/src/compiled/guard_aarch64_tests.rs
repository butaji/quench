use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::{
        ACTIVE_CONTEXT, CallContext, GuardSupport, TERMINATED_STATUS, WasmEntry, trap_status,
    };
use crate::compiled_ext_traits::*;
use std::sync::OnceLock;

use crate::compiled::guard_aarch64::*;
use std::sync::atomic::{AtomicUsize, Ordering};
static FORWARDED: AtomicUsize = AtomicUsize::new(0);

#[unsafe(naked)]
unsafe extern "C" fn clobber_and_poll(
    _: *mut CallContext,
    _: u64,
    _: u64,
    _: *const u64,
    _: *mut u64,
) -> u32 {
    core::arch::naked_asm!(
        "mov x19, #0",
        "mov x20, #0",
        "mov x21, #0",
        "mov x22, #0",
        "mov x23, #0",
        "mov x24, #0",
        "mov x25, #0",
        "mov x26, #0",
        "mov x27, #0",
        "mov x28, #0",
        "movi v8.16b, #0",
        "movi v9.16b, #0",
        "movi v10.16b, #0",
        "movi v11.16b, #0",
        "movi v12.16b, #0",
        "movi v13.16b, #0",
        "movi v14.16b, #0",
        "movi v15.16b, #0",
        "ldarb w9, [x1]",
        // This deliberately non-returning probe must fault before reaching here.
        "brk #0",
    );
}

#[test]
fn fault_recovery_preserves_all_callee_saved_words_and_vectors() {
    support().expect("Darwin arm64 fault recovery");
    let interrupt = quench_runtime::ExecutionInterrupt::default();
    let (page, bytes) = interrupt.poll_page().expect("owned host-sized page");
    assert_eq!(bytes, unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize);
    interrupt.request_termination();
    for guard in [false, true] {
        let mut context = CallContext::native_adapter(
            std::ptr::null_mut(),
            interrupt.attention_flag(),
            (!guard).then_some((page, bytes)),
        );
        if guard {
            context.guard_start = page;
            context.guard_end = page + bytes;
        }
        let outer = ACTIVE_CONTEXT.with(|active| active.replace(&mut context));
        let mut integers =
            std::array::from_fn::<_, 10, _>(|i| 0x1234_5678_9abc_0000_u64 + i as u64);
        let mut vectors = std::array::from_fn::<_, 8, _>(|i| 1.25_f64 + i as f64);
        let (expected_integers, expected_vectors) = (integers, vectors);
        let status = probe_callee_saved_registers(&mut context, page, &mut integers, &mut vectors);
        ACTIVE_CONTEXT.with(|active| active.set(outer));
        assert_eq!(
            status,
            if guard {
                trap_status(quench_runtime::WasmTrap::OutOfBoundsMemory)
            } else {
                TERMINATED_STATUS
            } as u64
        );
        assert_eq!(integers, expected_integers);
        assert_eq!(vectors, expected_vectors);
    }
}

/// Runs the trampoline on a fault with the given callee-saved integer and vector words as the
/// probe's inputs, returning its status; the words are left as the trampoline returns them.
fn probe_callee_saved_registers(
    context: &mut CallContext,
    page: usize,
    integers: &mut [u64; 10],
    vectors: &mut [f64; 8],
) -> u64 {
    let status: u64;
    // SAFETY: the trampoline owns the saved ABI frame, the page is protected,
    // and the active context supplies the matching recovery reservation.
    unsafe {
        core::arch::asm!(
            // LLVM reserves x19 internally. Preserve its own value while
            // probing the trampoline with a separately supplied sentinel.
            "str x19, [sp, #-{pair}]!", "mov x19, x6",
            "bl {trampoline}",
            "mov x6, x19", "ldr x19, [sp], #{pair}",
            trampoline = sym trampoline, pair = const PAIR_BYTES,
            inlateout("x0") context as *mut CallContext => status,
            in("x1") page, in("x2") 0_u64, in("x3") std::ptr::null::<u64>(),
            in("x4") std::ptr::null_mut::<u64>(), in("x5") clobber_and_poll as *const (),
            inout("x6") integers[0], inout("x20") integers[1], inout("x21") integers[2],
            inout("x22") integers[3], inout("x23") integers[4], inout("x24") integers[5],
            inout("x25") integers[6], inout("x26") integers[7], inout("x27") integers[8], inout("x28") integers[9],
            inout("v8") vectors[0], inout("v9") vectors[1], inout("v10") vectors[2], inout("v11") vectors[3],
            inout("v12") vectors[4], inout("v13") vectors[5], inout("v14") vectors[6], inout("v15") vectors[7],
            clobber_abi("C"),
        );
    }
    status
}

/// A native entry nested in the outer one: its own fault on its poll page must land here.
unsafe extern "C" fn nested(
    context: *mut CallContext,
    page: u64,
    bytes: u64,
    _: *const u64,
    out: *mut u64,
) -> u32 {
    assert_eq!(ACTIVE_CONTEXT.with(std::cell::Cell::get), context);
    // SAFETY: the outer entry lends its interrupt owner and protected page.
    let mut child = CallContext::native_adapter(
        std::ptr::null_mut(),
        unsafe { (&(*context)).interrupt },
        Some((page as usize, bytes as usize)),
    );
    let status = unsafe {
        crate::compiled::enter_wasm(
            &mut child,
            page,
            bytes,
            std::ptr::null(),
            std::ptr::null_mut(),
            clobber_and_poll,
        )
    };
    assert_eq!(i64::from(status), TERMINATED_STATUS);
    assert_eq!(ACTIVE_CONTEXT.with(std::cell::Cell::get), context);
    unsafe {
        out.write(42);
    }
    0
}

#[test]
fn nested_fault_returns_to_its_nearest_native_entry() {
    let interrupt = quench_runtime::ExecutionInterrupt::default();
    let (page, bytes) = interrupt.poll_page().unwrap();
    interrupt.request_termination();
    let mut context =
        CallContext::native_adapter(std::ptr::null_mut(), interrupt.attention_flag(), None);
    let before = ACTIVE_CONTEXT.with(std::cell::Cell::get);
    let mut result = 0;
    let status = unsafe {
        crate::compiled::enter_wasm(
            &mut context,
            page as u64,
            bytes as u64,
            std::ptr::null(),
            &mut result,
            nested,
        )
    };
    assert_eq!(status, 0);
    assert_eq!(result, 42);
    assert_eq!(ACTIVE_CONTEXT.with(std::cell::Cell::get), before);
}

#[test]
fn unrelated_signals_reach_the_previous_handlers() {
    const CHILD: &str = "QUENCH_TEST_DARWIN_FAULT_FORWARDING";
    if std::env::var_os(CHILD).is_none() {
        run_in_child_process(CHILD);
        return;
    }
    install_forwarding_predecessors();
    let first = OnceLock::new();
    let invalid = OnceLock::new();
    assert_partial_install_rejected(&first, &invalid);
    assert_eq!(
        unsafe { libc::raise(libc::SIGUSR2) },
        0,
        "partial install must restore its previous handler"
    );
    support().unwrap();
    for signal in [libc::SIGSEGV, libc::SIGBUS, libc::SIGSEGV] {
        assert_eq!(unsafe { libc::raise(signal) }, 0);
    }
    assert_eq!(FORWARDED.load(Ordering::Relaxed), 4);
    let predecessor = install_observer();
    fault_recovery_preserves_all_callee_saved_words_and_vectors();
    nested_fault_returns_to_its_nearest_native_entry();
    assert_eq!(unsafe { libc::raise(libc::SIGSEGV) }, 0);
    assert_eq!(FORWARDED.load(Ordering::Relaxed), 5);
    assert_eq!(
        unsafe { libc::sigaction(libc::SIGSEGV, &predecessor, std::ptr::null_mut()) },
        0
    );
    fault_recovery_preserves_all_callee_saved_words_and_vectors();
    assert_eq!(unsafe { libc::raise(libc::SIGSEGV) }, 0);
    assert_eq!(FORWARDED.load(Ordering::Relaxed), 6);
}

/// Checks that a guard-signal install with one invalid entry fails and rolls back its valid ones.
fn assert_partial_install_rejected(
    first: &OnceLock<libc::sigaction>,
    invalid: &OnceLock<libc::sigaction>,
) {
    assert!(
        crate::compiled::install_guard_signals(
            &[(libc::SIGUSR2, first), (-1, invalid)],
            fault as *const () as usize,
            libc::SA_SIGINFO
        )
        .is_none()
    );
}

/// Re-runs this test alone in a child process with `marker` set, and asserts that it succeeds.
fn run_in_child_process(marker: &str) {
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "compiled::guard_aarch64::tests::unrelated_signals_reach_the_previous_handlers",
            "--test-threads=1",
        ])
        .env(marker, "1")
        .status()
        .unwrap();
    assert!(status.success(), "signal-forwarding child: {status}");
}

/// Installs the test's predecessor handlers for SIGSEGV, SIGBUS and SIGUSR2: each one counts a forwarded signal.
fn install_forwarding_predecessors() {
    extern "C" fn previous(_: i32) {
        FORWARDED.fetch_add(1, Ordering::Relaxed);
    }
    extern "C" fn previous_info(
        signal: i32,
        info: *mut libc::siginfo_t,
        context: *mut libc::c_void,
    ) {
        assert_eq!(signal, libc::SIGSEGV);
        assert!(!info.is_null() && !context.is_null());
        FORWARDED.fetch_add(1, Ordering::Relaxed);
    }
    for signal in [libc::SIGSEGV, libc::SIGBUS, libc::SIGUSR2] {
        // SAFETY: this isolated child installs its own test handler.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = previous as *const () as usize;
            if signal == libc::SIGSEGV {
                action.sa_sigaction = previous_info as *const () as usize;
                action.sa_flags = libc::SA_SIGINFO;
            }
            libc::sigemptyset(&mut action.sa_mask);
            assert_eq!(libc::sigaction(signal, &action, std::ptr::null_mut()), 0);
        }
    }
}

/// Installs the observer over SIGSEGV, as the Node observer does, and returns the native predecessor it replaces.
fn install_observer() -> libc::sigaction {
    extern "C" fn observer(signal: i32, info: *mut libc::siginfo_t, context: *mut libc::c_void) {
        if unsafe { quench_runtime::vm::NativeFaultHandler::resume(signal, info, context) } {
            return;
        }
        FORWARDED.fetch_add(1, Ordering::Relaxed);
    }
    // Model the Node observer: prepare first, consume owned faults before
    // host delivery, then restore the native predecessor on unsubscribe.
    quench_runtime::vm::NativeFaultHandler::prepare(libc::SIGSEGV);
    let mut predecessor: libc::sigaction = unsafe { std::mem::zeroed() };
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = observer as *const () as usize;
        action.sa_flags = libc::SA_SIGINFO;
        libc::sigemptyset(&mut action.sa_mask);
        assert_eq!(libc::sigaction(libc::SIGSEGV, &action, &mut predecessor), 0);
    }
    predecessor
}
