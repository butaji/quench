use crate::domain::Domain;
use crate::heap::Heap;
use crate::repr::word::{Boxed, SMALL_INT_MAX, Shape};
use crate::term::{Store, T};

/// The first integer past the 48-bit payload: the smallest one that is interned.
pub(crate) const WIDE: i64 = SMALL_INT_MAX + 1;
const SMALL: i64 = 7;

#[test]
fn byte_strings_and_symbols_are_interned() {
    let mut h = Heap::new();
    assert_eq!(h.bytes(b"abc"), h.bytes(b"abc"));
    assert_ne!(h.bytes(b"abc"), h.bytes(b"abd"));
    assert_eq!(h.sym("abc"), h.sym("abc"));
    assert_ne!(h.sym("abc"), h.bytes(b"abc"), "a symbol is not a byte string");
    let (sym, text) = (h.sym("abc"), h.bytes(b"abc"));
    assert_eq!(h.sym_text(sym), Some(text));
    assert_eq!(h.as_bytes(sym), None);
}

#[test]
fn truth_values_are_the_symbols_true_and_false() {
    let mut h = Heap::new();
    let (t, f) = (h.truth(true), h.truth(false));
    assert_eq!(t, h.sym("true"));
    assert_eq!(f, h.sym("false"));
    assert_ne!(t, f);
    assert!(h.is_sym(t) && h.is_sym(f));
}

#[test]
fn tuples_compare_structurally_and_nil_is_the_empty_list() {
    let mut h = Heap::new();
    let (a, b) = (h.int(1), h.int(2));
    let (ab, ab_again) = (h.list(&[a, b]), h.list(&[a, b]));
    assert_ne!(ab, ab_again, "each list is a fresh tuple");
    assert!(h.eq(ab, ab_again));
    let (ba, a_only) = (h.list(&[b, a]), h.list(&[a]));
    assert!(!h.eq(ab, ba));
    assert!(!h.eq(ab, a_only));
    let inner = h.list(&[a]);
    let outer = h.list(&[inner, b]);
    let inner_again = h.list(&[a]);
    let outer_again = h.list(&[inner_again, b]);
    assert!(h.eq(outer, outer_again));
    assert_eq!(h.list(&[]), h.nil());
    assert_eq!(h.list(&[]), h.nil());
    assert_eq!(h.items(h.nil()), Some(&[][..]));
    let pair = h.list(&[a, b]);
    assert_eq!(h.items(pair), Some(&[a, b][..]));
}

#[test]
fn small_integers_are_inline_and_wide_ones_are_interned() {
    let mut h = Heap::new();
    assert_eq!(h.int(SMALL).to_bits(), Boxed::small_int(SMALL).expect("fits").to_bits());
    assert!(h.bigs.is_empty(), "a 48-bit integer takes no table entry");
    let wide = h.int(WIDE);
    assert_eq!(wide, h.int(WIDE));
    assert!(matches!(wide.shape(), Shape::Big(_)));
    assert_eq!(h.as_int(wide), Some(WIDE));
    let min = h.int(i64::MIN);
    assert_eq!(h.as_int(min), Some(i64::MIN));
    assert_eq!(h.bigs.len(), 2);
}

#[test]
fn doubles_keep_bits_and_nan_is_canonical() {
    let mut h = Heap::new();
    let (x, two) = (h.f64(1.5), h.int(2));
    assert_eq!(h.as_f64(x), Some(1.5));
    assert_eq!(h.f64(f64::NAN), h.f64(-f64::NAN));
    let two_f = h.f64(2.0);
    assert_eq!(h.as_int(two_f), None, "a double is not an integer");
    assert_eq!(h.as_f64(two), None, "an integer is not a double");
}

#[test]
fn cells_are_mutable_and_addressed_by_index() {
    let mut h = Heap::new();
    let c = h.cell_new(2);
    let addr = h.cell_addr(c).expect("a cell");
    assert_eq!(h.cell_items(addr), Some(&[h.nil(), h.nil()][..]));
    let v = h.int(SMALL);
    assert_eq!(h.cell_store(addr, 1, v), Some(()));
    assert_eq!(h.cell_items(addr), Some(&[h.nil(), v][..]));
    assert_eq!(h.cell_store(addr, 2, v), None);
}

#[test]
fn hashes_are_small_and_follow_equality() {
    let mut h = Heap::new();
    let s = h.bytes(b"key");
    let again = h.bytes(b"key");
    assert_eq!(h.hash(s), h.hash(again));
    let wide = h.int(WIDE);
    assert!(h.hash(wide) < WIDE as u64, "hashes fit a 48-bit integer");
}

#[test]
fn written_bytes_are_appended_to_output() {
    let mut h = Heap::new();
    let s = h.bytes(b"hi ");
    assert_eq!(h.write(s), Some(()));
    let one = h.int(1);
    assert_eq!(h.write(one), None);
    assert_eq!(h.out, b"hi ");
}

/// Quoted constant, as a term and back.
fn round_trip(store: &mut Store, t: T) {
    let mut h = Heap::new();
    let w = h.from_term(store, t);
    assert_eq!(h.to_term(w, store), t, "{}", crate::read::print(store, t));
}

#[test]
fn quoted_constants_round_trip_through_words() {
    let mut store = Store::new();
    let nan = store.f64(f64::NAN);
    let neg_zero = store.f64(-0.0);
    let wide = store.int(WIDE);
    let min = store.int(i64::MIN);
    let s = store.atom("x");
    let b = store.bytes(b"text");
    let inner = store.list(&[wide, neg_zero]);
    let nested = store.list(&[s, b, inner, store.nil]);
    for t in [nan, neg_zero, wide, min, s, b, inner, nested, store.nil] {
        round_trip(&mut store, t);
    }
}

#[test]
fn equal_quoted_constants_give_equal_words() {
    let mut store = Store::new();
    let mut h = Heap::new();
    let a = store.bytes(b"same");
    let b = store.bytes(b"same");
    assert_eq!(h.from_term(&store, a), h.from_term(&store, b));
}

