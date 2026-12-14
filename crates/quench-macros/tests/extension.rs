#![deny(unused_attributes)]

struct Receiver;

#[quench_macros::ext(Operations)]
impl Receiver {
    #[cfg_attr(all(), inline(always), doc = "Returns one.")]
    fn value(&self) -> usize {
        1
    }

    #[cfg_attr(true, cfg_attr(all(), cfg(any())), inline(always))]
    fn excluded(&self) {}
}

#[test]
fn conditional_attributes_respect_the_declaration_and_body_boundary() {
    assert_eq!(Receiver.value(), 1);
}
