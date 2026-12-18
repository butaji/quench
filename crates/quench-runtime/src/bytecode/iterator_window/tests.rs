use super::*;

#[test]
fn iterator_results_fit_exactly_and_never_overlap_inputs() {
    for count in 0..=u16::MAX {
        let base = Register::from_raw(7);
        let layout = IteratorWindow::checked(base, usize::from(count), u16::MAX);
        assert_eq!(
            layout.is_some(),
            11 + u32::from(count) <= u32::from(u16::MAX)
        );
        if let Some(layout) = layout {
            let results = layout.results();
            assert_eq!(results.end(), 11 + u32::from(count));
            assert!(layout.inputs().into_iter().all(|r| !results.contains(r)));
            let end = base.raw() + layout.width();
            assert_eq!(
                IteratorWindow::checked(base, usize::from(count), end),
                Some(layout)
            );
            assert!(IteratorWindow::checked(base, usize::from(count), end - 1).is_none());
        }
    }
    assert!(IteratorWindow::checked(Register::from_raw(0), usize::MAX, u16::MAX).is_none());
}
