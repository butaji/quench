use super::*;
const VM_INHERIT_NONE: u32 = 2; // Darwin mach/vm_inherit.h.

#[test]
fn admission_requires_one_complete_private_unwired_text_region() {
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
    let start = page;
    let make = || Region {
        address: start as u64,
        size: page as u64,
        protection: TEXT_PROTECTION as u32,
        max_protection: TEXT_PROTECTION as u32,
        inheritance: VM_INHERIT_COPY as u32,
        ..Region::default()
    };
    assert!(make().is_main_text(start, page, page));
    for mutate in [
        |r: &mut Region| r.size *= 2,
        |r: &mut Region| r.address += 1,
        |r: &mut Region| r.offset = 1,
        |r: &mut Region| r.protection |= libc::PROT_WRITE as u32,
        |r: &mut Region| r.max_protection |= libc::PROT_WRITE as u32,
        |r: &mut Region| r.flags |= PROC_REGION_SUBMAP,
        |r: &mut Region| r.flags |= PROC_REGION_SHARED,
        |r: &mut Region| r.user_wired_count = 1,
        |r: &mut Region| r.inheritance = VM_INHERIT_NONE,
    ] {
        let mut region = make();
        mutate(&mut region);
        assert!(!region.is_main_text(start, page, page));
    }
    assert!(!make().is_main_text(start, page, 0));
    assert!(!make().is_main_text(start + 1, page, page));
}

#[test]
fn remapping_live_text_preserves_execution_and_mapping_contract() {
    let _release = RELEASE.lock().unwrap();
    assert!(
        remap_main_text(),
        "the test host must admit its live main text"
    );
    // Admission after remapping checks the complete region and unchanged permissions.
    assert!(remap_main_text());
}
