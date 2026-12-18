
use super::*;

#[test]
fn record_marks_have_one_winner_per_bit_across_workers() {
    let mut block = RecordBlock::new();
    let start = OCCUPANCY_WORD_BITS - 1;
    let end = start + 3;
    block.set_occupancy_range(start, end, true);
    let wins = std::thread::scope(|scope| {
        let block = &block;
        let workers: Vec<_> = (0..4)
            .map(|_| scope.spawn(move || (start..end).filter(|&i| block.mark_if_new(i)).count()))
            .collect();
        workers.into_iter().map(|worker| worker.join().unwrap()).sum::<usize>()
    });
    assert_eq!(wins, end - start);
    assert!((start..end).all(|i| block.is_marked(i)));
    assert!(!block.is_marked(start - 1));
    assert!(!block.is_marked(end));
}

#[test]
fn native_mark_words_follow_occupancy_without_padding() {
    let bytes = core::mem::size_of::<[u64; BLOCK_WORDS]>();
    assert_eq!(core::mem::offset_of!(RecordBlock, marked), bytes);
    assert_eq!(core::mem::size_of::<RecordBlock>(), 4 * bytes);
}
