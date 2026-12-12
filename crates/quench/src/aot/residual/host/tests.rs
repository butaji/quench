#[cfg(target_os = "linux")]
use super::unwind::context;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use super::unwind::darwin_context;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn verify_ucontext_offsets() {
    let uc = std::mem::MaybeUninit::<libc::ucontext_t>::zeroed();
    let base = uc.as_ptr() as usize;
    // SAFETY: computing field offsets within a zeroed `ucontext_t` without reading values.
    let greg = |index: libc::c_int| unsafe {
        let gregs = &raw const (*uc.as_ptr()).uc_mcontext.gregs;
        (gregs
            .cast::<u8>()
            .add((index as usize) * core::mem::size_of::<libc::greg_t>()) as usize)
            - base
    };
    assert_eq!(greg(libc::REG_RBP), context::FP);
    assert_eq!(greg(libc::REG_RSP), context::SP);
    assert_eq!(greg(libc::REG_RIP), context::PC);
    assert_eq!(greg(libc::REG_RAX), context::PAYLOAD);
    assert_eq!(context::LINK, None);
}

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
#[test]
fn verify_ucontext_offsets() {
    let uc = std::mem::MaybeUninit::<libc::ucontext_t>::zeroed();
    let base = uc.as_ptr() as usize;
    // SAFETY: computing field offsets within a zeroed `ucontext_t` without reading values.
    let reg = |index: usize| unsafe {
        let regs = &raw const (*uc.as_ptr()).uc_mcontext.regs;
        (regs.cast::<u8>().add(index * core::mem::size_of::<u64>()) as usize) - base
    };
    assert_eq!(reg(29), context::FP);
    assert_eq!(reg(31), context::SP);
    assert_eq!(reg(32), context::PC);
    assert_eq!(reg(0), context::PAYLOAD);
    assert_eq!(context::LINK, Some(reg(30)));
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn verify_ucontext_offsets() {
    assert_eq!(
        std::mem::offset_of!(libc::ucontext_t, uc_mcontext),
        darwin_context::UC_MCONTEXT
    );
    let mc = std::mem::MaybeUninit::<libc::__darwin_mcontext64>::zeroed();
    let base = mc.as_ptr() as usize;
    // SAFETY: computing field offsets within a zeroed `__darwin_mcontext64` without reading values.
    let rel = |ptr: *const u64| (ptr as usize) - base;
    unsafe {
        let ss = &raw const (*mc.as_ptr()).__ss;
        assert_eq!(rel(&raw const (*ss).__x[0]), darwin_context::PAYLOAD);
        assert_eq!(rel(&raw const (*ss).__fp), darwin_context::FP);
        assert_eq!(rel(&raw const (*ss).__lr), darwin_context::LINK);
        assert_eq!(rel(&raw const (*ss).__sp), darwin_context::SP);
        assert_eq!(rel(&raw const (*ss).__pc), darwin_context::PC);
    }
}
