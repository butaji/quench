use super::*;

#[test]
fn interning_is_stable_and_reads_back() {
    assert_eq!(intern(0), LayoutId::from_raw(0));
    assert_eq!(word(LayoutId::from_raw(0)), 0);
    let a = intern(0x1234_5678_9abc_def0);
    let b = intern(0x0fed_cba9_8765_4321);
    assert_ne!(a, b);
    assert_eq!(intern(0x1234_5678_9abc_def0), a);
    assert_eq!(word(a), 0x1234_5678_9abc_def0);
    assert_eq!(word(b), 0x0fed_cba9_8765_4321);
    let other = std::thread::spawn(|| intern(0x1234_5678_9abc_def0))
        .join()
        .unwrap();
    assert_eq!(other, a);
}

#[test]
fn colliding_rows_keep_their_ids_after_promotion() {
    let bucket = |row| crate::fibonacci::slot(row, CACHE_BITS);
    let rows: Vec<_> = (1..)
        .filter(|&row| bucket(row) == bucket(1))
        .take(32)
        .collect();
    let ids: Vec<_> = rows.iter().copied().map(intern).collect();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..8 {
                    for (&row, &id) in rows.iter().zip(&ids) {
                        assert_eq!(intern(row), id);
                        assert_eq!(word(id), row);
                    }
                }
            });
        }
    });
}

#[test]
fn rejected_suffix_publishes_no_ids() {
    let mut index = MAP.lock().unwrap();
    let mut rows: Vec<_> = index.rows().collect();
    let next = index.next;
    let fresh = (1..).find(|&row| !index.contains(row)).unwrap();
    rows.extend([fresh, fresh]);
    assert_eq!(index.install(&rows), None);
    assert_eq!(index.next, next);
    assert!(!index.contains(fresh));
    *rows.last_mut().unwrap() = 0;
    assert_eq!(index.install(&rows), None);
    rows.pop();
    assert_eq!(index.install(&rows), Some(()));
    assert_eq!(index.install(&rows), Some(()));
    assert_eq!(index.next, next + 1);
    rows[0] = 0;
    assert_eq!(index.install(&rows), None);
    drop(index);
    assert_eq!(intern(fresh).raw(), next);
}

#[test]
fn concurrent_intern_and_read_back() {
    const THREADS: u64 = 4;
    const WORDS_PER_THREAD: u64 = 256;
    const SHARED_WORD_BASE: u64 = 0x517c_c1b7_2722_0a00;
    const UNIQUE_THREAD_SHIFT: u32 = 32;
    const UNIQUE_WORD_BIAS: u64 = 1;

    let barrier = std::sync::Arc::new(std::sync::Barrier::new(THREADS as usize));
    let handles: Vec<_> = (0..THREADS)
        .map(|tid| {
            let barrier = std::sync::Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                for step in 0..WORDS_PER_THREAD {
                    let shared = SHARED_WORD_BASE | step;
                    let unique = ((tid + UNIQUE_WORD_BIAS) << UNIQUE_THREAD_SHIFT) | step;
                    assert_eq!(word(intern(shared)), shared);
                    assert_eq!(word(intern(unique)), unique);
                }
            })
        })
        .collect();
    for handle in handles {
        handle.join().unwrap();
    }
}
