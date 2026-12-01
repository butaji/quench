use super::ThinBoxSlice;

#[test]
fn empty_thin_slices_share_the_static_header() {
    let empty: ThinBoxSlice<std::rc::Rc<i32>> = Vec::new().into_boxed_slice().into();
    let other = ThinBoxSlice::<std::rc::Rc<i32>>::from_exact_iter(std::iter::empty());
    assert!(empty.is_empty() && other.is_empty());
    assert_eq!(empty.allocated_bytes(), 0);
    assert_eq!(empty.header, other.header);
    let copy = empty;
    assert_eq!(copy.len(), 0);
    let built: ThinBoxSlice<i32> = ThinBoxSlice::from_exact_iter([1, 2, 3].into_iter());
    assert_eq!(&*built, &[1, 2, 3]);
}

#[test]
fn thin_slices_round_trip_and_drop_their_elements() {
    let shared = std::rc::Rc::new(7);
    let slice: ThinBoxSlice<std::rc::Rc<i32>> = vec![shared.clone(), shared.clone()]
        .into_boxed_slice()
        .into();
    assert_eq!(slice.len(), 2);
    assert_eq!(std::rc::Rc::strong_count(&shared), 3);
    let copy = slice.clone();
    assert_eq!(std::rc::Rc::strong_count(&shared), 5);
    drop(slice);
    drop(copy);
    assert_eq!(std::rc::Rc::strong_count(&shared), 1);
    let made: ThinBoxSlice<_> = ThinBoxSlice::try_from_fn(3, |_| Some(shared.clone())).unwrap();
    assert_eq!(std::rc::Rc::strong_count(&shared), 4);
    drop(made);
    assert!(
        ThinBoxSlice::<_>::try_from_fn(3, |index| (index < 2).then(|| shared.clone())).is_none()
    );
    assert_eq!(std::rc::Rc::strong_count(&shared), 1);
    let empty: ThinBoxSlice<u64> = Vec::new().into_boxed_slice().into();
    assert!(empty.is_empty());
    assert_eq!(size_of::<ThinBoxSlice<u64>>(), size_of::<usize>());
}

#[test]
fn allocation_extent_includes_header_padding_and_ignores_mark() {
    #[repr(align(32))]
    #[derive(Clone, Copy)]
    struct Aligned(u8);
    let mut slice: ThinBoxSlice<Aligned> = ThinBoxSlice::from_slice(&[Aligned(7); 3]);
    assert_eq!(slice.allocated_bytes(), 4 * size_of::<Aligned>());
    slice.mark();
    assert_eq!(slice.allocated_bytes(), 4 * size_of::<Aligned>());
    assert_eq!(slice[2].0, 7);
}

#[test]
fn prefixed_slices_zero_their_prefix_and_keep_the_header_layout() {
    let slice: ThinBoxSlice<u64, 2> = ThinBoxSlice::from_slice(&[5, 6, 7]);
    let prefix = ThinBoxSlice::<u64, 2>::prefix(slice.storage());
    // SAFETY: the prefix words precede the live slice's header.
    unsafe { assert_eq!((*prefix, *prefix.add(1)), (0, 0)) };
    assert_eq!(&*slice, &[5, 6, 7]);
    assert_eq!(slice.allocated_bytes(), 6 * size_of::<u64>());
    let empty: ThinBoxSlice<u64, 2> = ThinBoxSlice::default();
    let prefix = ThinBoxSlice::<u64, 2>::prefix(empty.storage());
    // SAFETY: an empty slice's prefix is the shared empty header's zeros.
    unsafe { assert_eq!((*prefix, *prefix.add(1)), (0, 0)) };
    let copy = slice.clone();
    drop(slice);
    assert_eq!(&*copy, &[5, 6, 7]);
}
