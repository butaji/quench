use super::{insert_span, normalize_spans, spans_contain};

#[test]
fn spans_answer_containment_as_a_scan_does() {
    let mut spans = vec![(10, 20), (0, 100), (200, 300), (210, 220), (150, 160)];
    normalize_spans(&mut spans);
    assert_eq!(spans, vec![(0, 100), (150, 160), (200, 300)]);
    assert!(spans_contain(&spans, 30, 40));
    assert!(spans_contain(&spans, 0, 100));
    assert!(!spans_contain(&spans, 100, 120));
    assert!(!spans_contain(&spans, 140, 155));
    insert_span(&mut spans, 120, 170);
    assert_eq!(spans, vec![(0, 100), (120, 170), (200, 300)]);
    assert!(spans_contain(&spans, 151, 159));
}
