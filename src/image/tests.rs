use super::layout::{PAGE, QCODE_BASE, QDATA_BASE, QDATA_RESERVE};
use super::*;

fn executable(bootstrap: &[u8], code: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
    super::executable(bootstrap, code, &[(Language::Lua, data.to_vec())])
}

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

/// `bytes` as the file of an executable: written, opened, and unlinked (the open file stays).
fn file_of(bytes: &[u8]) -> File {
    let path = std::env::temp_dir().join(format!("qlimg-test-{}-{}", std::process::id(), bytes.len()));
    std::fs::write(&path, bytes).expect("a test file");
    let file = File::open(&path).expect("a test file");
    std::fs::remove_file(&path).expect("a test file");
    file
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
fn the_segments_are_read_back_at_page_aligned_offsets() {
    let qdata = image(1, &[0], imports::ABI);
    let exe = executable(b"bootstrap", b"code", &qdata).unwrap();
    let segs = trailer::read(&file_of(&exe)).unwrap().expect("an image");
    let code = segs.iter().find(|s| s.vaddr == QCODE_BASE).expect(".qcode");
    assert_eq!((code.offset % PAGE, &exe[code.offset..code.offset + code.filesz]), (0, &b"code"[..]));
    let data = segs.iter().find(|s| s.vaddr == QDATA_BASE).expect(".qdata");
    assert_eq!((data.offset % PAGE, &exe[data.offset..data.offset + data.filesz]), (0, &qdata[..]));
    assert!(exe.starts_with(b"bootstrap"));
}

#[test]
fn an_executable_without_an_image_reads_none() {
    assert!(trailer::read(&file_of(b"bootstrap bytes")).unwrap().is_none());
}

#[test]
fn an_image_cannot_take_a_second_image() {
    let once = executable(b"bootstrap", &[], &image(1, &[0], imports::ABI)).unwrap();
    assert!(executable(&once, &[], &image(1, &[0], imports::ABI)).is_err());
}

#[test]
fn an_image_of_other_imports_is_refused() {
    let err = executable(b"bootstrap", &[], &image(1, &[0], !imports::ABI)).unwrap_err();
    assert!(err.contains("ABI"), "{err}");
}

#[test]
fn the_image_range_is_the_reservation() {
    assert!(alloc::in_image(QDATA_BASE as *const u8));
    assert!(alloc::in_image((QDATA_BASE + QDATA_RESERVE - 1) as *const u8));
    assert!(!alloc::in_image((QDATA_BASE + QDATA_RESERVE) as *const u8));
    assert!(!alloc::in_image((QDATA_BASE - 1) as *const u8));
}
