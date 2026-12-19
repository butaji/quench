use super::elf::{PT_LOAD, phdrs};
use super::layout::{PAGE, QCODE_BASE, QDATA_BASE, QDATA_RESERVE};
use super::*;

/// Pages with a nonzero byte at the given indices, `n` pages in all.
fn pages(n: usize, used: &[usize]) -> Vec<u8> {
    let mut b = vec![0; n * PAGE];
    used.iter().for_each(|&i| b[i * PAGE + 1] = 1);
    b
}

/// `pages` starting with an image header built against `abi`.
fn image(n: usize, used: &[usize], abi: u64) -> Vec<u8> {
    let mut b = pages(n, used);
    let (m, a) = (std::mem::offset_of!(Header, magic), std::mem::offset_of!(Header, abi));
    b[m..m + MAGIC.len()].copy_from_slice(&MAGIC);
    b[a..a + size_of::<u64>()].copy_from_slice(&abi.to_le_bytes());
    b
}

#[test]
fn long_zero_runs_become_segment_tails() {
    let gap = ZERO_RUN_PAGES;
    let b = pages(gap + 6, &[0, gap + 1, gap + 4]);
    let segs = qdata_segments(&b);
    let shape: Vec<_> = segs.iter().map(|s| (s.vaddr - QDATA_BASE, s.bytes.len(), s.memsz)).collect();
    assert_eq!(shape, [(0, PAGE, (gap + 1) * PAGE), ((gap + 1) * PAGE, 4 * PAGE, QDATA_RESERVE - (gap + 1) * PAGE)]);
}

#[test]
fn short_zero_runs_stay_in_the_file() {
    let b = pages(4, &[0, 3]);
    let segs = qdata_segments(&b);
    assert_eq!(segs.len(), 1);
    assert_eq!(segs[0].bytes.len(), b.len());
}

#[test]
fn segments_are_appended_with_a_mapped_table() {
    let boot = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let qdata = image(1, &[0], imports::ABI);
    let exe = executable(&boot, b"code", &qdata).unwrap();
    let all = phdrs(&exe).unwrap();
    assert!(phdrs(&boot).unwrap().iter().filter(|p| p.kind != elf::PT_PHDR).all(|p| all.contains(p)));
    // One PT_PHDR, naming the table: musl takes the load base from the last one it reads.
    let phdr_entries: Vec<_> = all.iter().filter(|p| p.kind == elf::PT_PHDR).collect();
    assert_eq!(phdr_entries.len(), 1);
    let load = |vaddr: usize| *all.iter().find(|p| p.kind == PT_LOAD && p.vaddr as usize == vaddr).unwrap();
    let table = load(phdr_entries[0].vaddr as usize);
    // qemu-user's AT_PHDR is the first load's base plus e_phoff: the table is where that names it.
    let first = *phdrs(&boot).unwrap().iter().find(|p| p.kind == PT_LOAD).unwrap();
    assert_eq!(table.vaddr, first.vaddr - first.offset + table.offset);
    assert_eq!(phdrs(&exe).unwrap().len() * elf::PHDR_SIZE, table.filesz as usize);
    let at = |p: elf::Phdr| &exe[p.offset as usize..(p.offset + p.filesz) as usize];
    assert_eq!(at(load(QCODE_BASE)), b"code");
    assert_eq!(at(load(QDATA_BASE)), &qdata[..]);
    assert!(all.iter().all(|p| p.kind != PT_LOAD || p.offset % PAGE as u64 == p.vaddr % PAGE as u64));
}

#[test]
fn an_image_cannot_take_a_second_image() {
    let boot = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let once = executable(&boot, &[], &image(1, &[0], imports::ABI)).unwrap();
    assert!(executable(&once, &[], &image(1, &[0], imports::ABI)).is_err());
}

#[test]
fn an_image_of_other_imports_is_refused() {
    let boot = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let err = executable(&boot, &[], &image(1, &[0], !imports::ABI)).unwrap_err();
    assert!(err.contains("ABI"), "{err}");
}

#[test]
fn the_image_range_is_the_reservation() {
    assert!(alloc::in_image(QDATA_BASE as *const u8));
    assert!(alloc::in_image((QDATA_BASE + QDATA_RESERVE - 1) as *const u8));
    assert!(!alloc::in_image((QDATA_BASE + QDATA_RESERVE) as *const u8));
    assert!(!alloc::in_image((QDATA_BASE - 1) as *const u8));
}
