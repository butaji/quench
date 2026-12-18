use super::*;

#[test]
fn composed_step_borrows_across_the_word_boundary() {
    let mut stage = crate::staged::Concrete::new();
    for n in [1, 2, 1u64 << u32::BITS, (1u64 << 53) + 1, i64::MAX as u64] {
        let (parts, _) = Halves.run(&mut stage, Remaining(n), &mut Output(None));
        let actual = seq(Decrement, Halves).run(&mut stage, parts, &mut Output(None));
        let expected = Halves.run(&mut stage, Remaining(n - 1), &mut Output(None));
        assert_eq!(actual, expected);
    }
}
