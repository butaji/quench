use super::unwind::context;

#[cfg(target_arch = "x86_64")]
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

#[cfg(target_arch = "aarch64")]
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
