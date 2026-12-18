use super::*;

#[test]
fn boundary_in_final_page_retains_the_entire_prefix() {
    assert_eq!(Release(AllImages, 0x3fff).first_page(0x1000, 0x4000, 4096), 0x4000);
    assert_eq!(Release(AllImages, 0x2000).first_page(0x1000, 0x4000, 4096), 0x2000);
    assert_eq!(Release(AllImages, 0x4000).first_page(0x1000, 0x4000, 4096), 0x1000);
}

#[test]
fn preinit_skips_the_executable_until_the_full_release() {
    type Loader = Walk<Release<LoaderText>>;
    assert_eq!(Loader::select_image(Some(0)), None);
    assert_eq!(Loader::select_image(Some(b'/' as libc::c_char)), Some(Image::Library));
    assert_eq!(Loader::select_image(None), None);
    assert_eq!(Loader::select_image(Some(b'l' as libc::c_char)), None);
    assert_eq!(Walk::<Release<AllImages>>::select_image(Some(0)), Some(Image::Main));
}

#[test]
fn compiler_pages_exclude_both_live_neighbors() {
    assert_eq!(Walk::<CompilerImage>::select_image(Some(b'/' as libc::c_char)), None);
    let range = |start, end| CompilerImage { start, end, constants: 0 }.text_pages(0x1000, 0x6000, 4096);
    assert_eq!(range(0x1001, 0x4fff), Some((0x2000, 0x4000)));
    assert_eq!(range(0x2000, 0x3000), Some((0x2000, 0x3000)));
    assert_eq!(range(0x2001, 0x3fff), None);
    assert_eq!(range(0x4000, 0x2000), None);
    assert_eq!(range(0, 0x4000), None);
    assert_eq!(range(0x2000, 0x6000), None);
}

#[test]
fn constants_retire_only_full_pages_after_marker_in_own_segment() {
    assert_eq!(constant_pages(0x2fff, 0x2000, 0x6000, 4096), Some((0x3000, 0x6000)));
    assert_eq!(constant_pages(0x2fff, 0x2000, 0x5fff, 4096), Some((0x3000, 0x5000)));
    assert_eq!(constant_pages(0x2fff, 0x3000, 0x6000, 4096), None);
    assert_eq!(constant_pages(0x2fff, 0x2000, 0x3000, 4096), None);
    assert_eq!(constant_pages(0x2000, 0x2000, 0x6000, 4096), Some((0x3000, 0x6000)));
}

#[test]
fn bootstrap_retires_only_main_text() {
    type Bootstrap = Walk<Release<BootstrapText>>;
    assert_eq!(Bootstrap::select_image(Some(0)), Some(Image::Main));
    assert_eq!(Bootstrap::select_image(Some(b'/' as libc::c_char)), None);
    let walk = Walk { action: Release(BootstrapText, 0), page: 4096 };
    // SAFETY: ELF program headers contain only integers.
    let mut h: libc::Elf64_Phdr = unsafe { std::mem::zeroed() };
    h.p_type = libc::PT_LOAD;
    h.p_memsz = 4096;
    h.p_flags = libc::PF_R;
    assert_eq!(walk.range(4096, Image::Main, &h), None);
    h.p_flags |= libc::PF_X;
    assert_eq!(walk.range(4096, Image::Main, &h), Some((4096, 8192)));
    h.p_flags |= libc::PF_W;
    assert_eq!(walk.range(4096, Image::Main, &h), None);
}

#[test]
fn release_excludes_writable_loads_library_data_and_relro() {
    let walk = Walk { action: Release(AllImages, 0), page: 4096 };
    let loader = Walk { action: Release(LoaderText, 0), page: 4096 };
    // SAFETY: ELF program headers contain only integers.
    let mut h: libc::Elf64_Phdr = unsafe { std::mem::zeroed() };
    h.p_type = libc::PT_LOAD;
    h.p_vaddr = 7;
    h.p_memsz = 4096;
    assert_eq!(walk.range(4096, Image::Library, &h), None);
    assert_eq!(walk.range(4096, Image::Main, &h), Some((4096, 12288)));
    assert_eq!(loader.range(4096, Image::Library, &h), None);
    h.p_flags = libc::PF_X;
    assert_eq!(loader.range(4096, Image::Library, &h), Some((4096, 12288)));
    assert_eq!(walk.range(4096, Image::Library, &h), Some((4096, 12288)));
    h.p_flags |= libc::PF_W;
    assert_eq!(loader.range(4096, Image::Library, &h), None);
    assert_eq!(walk.range(4096, Image::Main, &h), None);
    h.p_type = libc::PT_GNU_RELRO;
    assert_eq!(walk.range(4096, Image::Main, &h), None);
}
