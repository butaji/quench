use super::*;

#[test]
fn clean_runs_match_page_classification_across_groups() {
    const FLAGS: [u64; 8] = [
        0,
        PAGEMAP_FILE,
        PAGEMAP_PRESENT,
        PAGEMAP_PRESENT | PAGEMAP_FILE,
        PAGEMAP_SWAPPED,
        PAGEMAP_SWAPPED | PAGEMAP_FILE,
        PAGEMAP_SWAPPED | PAGEMAP_PRESENT,
        PAGEMAP_SWAPPED | PAGEMAP_PRESENT | PAGEMAP_FILE,
    ];
    for count in 0..=2 * GROUP + 1 {
        for flag in FLAGS {
            for position in 0..=count {
                let mut entries = vec![0u64.to_le_bytes(); count];
                for entry in entries.iter_mut().skip(position).take(2) {
                    *entry = (flag | 17).to_le_bytes();
                }
                check_runs(&entries);
            }
        }
        check_runs(&vec![PAGEMAP_PRESENT.to_le_bytes(); count]);
    }
}

fn check_runs(entries: &[PageEntry]) {
    let page = 4096;
    let start = 3 * page;
    let runs = clean_runs(entries, start, page);
    assert!(runs.iter().all(|(a, b)| a < b && a % page == 0 && b % page == 0));
    assert!(runs.windows(2).all(|pair| pair[0].1 < pair[1].0));
    let actual = runs.into_iter().flat_map(|(a, b)| (a..b).step_by(page));
    let expected = entries.iter().enumerate().filter_map(|(index, entry)| {
        let word = u64::from_le_bytes(*entry);
        let clean = word & PAGEMAP_SWAPPED == 0
            && (word & PAGEMAP_PRESENT == 0 || word & PAGEMAP_FILE != 0);
        clean.then_some(start + index * page)
    });
    assert!(actual.eq(expected));
}

/// A private file mapping's written page is a private copy, left out of the runs; a page
/// read and a page never touched both still hold the file's contents.
#[test]
fn file_page_runs_leave_out_written_pages() {
    let page = super::super::page_size();
    let pages = 3;
    let (path, start) = map_test_file(page * pages);
    // SAFETY: both pages lie in the mapping above.
    unsafe {
        std::ptr::write_volatile((start + page) as *mut u8, 2);
        std::ptr::read_volatile((start + 2 * page) as *const u8);
    }
    let runs = super::file_page_runs(start, start + page * pages);
    // SAFETY: the mapping above, no longer used.
    unsafe {
        libc::munmap(start as *mut libc::c_void, page * pages);
    }
    std::fs::remove_file(&path).unwrap();
    assert_eq!(runs, [(start, start + page), (start + 2 * page, start + 3 * page)]);
}

/// Maps `length` bytes of a new file, filled with ones, read-write and private: the path of
/// the file and the mapping's address.
fn map_test_file(length: usize) -> (std::path::PathBuf, usize) {
    use std::io::Write;
    use std::os::fd::AsRawFd;
    let path =
        std::env::temp_dir().join(format!("quench-file-page-runs-{}", std::process::id()));
    std::fs::File::create(&path).and_then(|mut file| file.write_all(&vec![1; length])).unwrap();
    let file = std::fs::File::open(&path).unwrap();
    // SAFETY: a fresh private mapping of the file, unmapped by the test.
    let start = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            length,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE,
            file.as_raw_fd(),
            0,
        )
    };
    assert_ne!(start, libc::MAP_FAILED);
    (path, start as usize)
}
