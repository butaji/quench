//! Project the possible sources once per opcode. A consumer pays only for
//! the sources it visits, in catalog order, including duplicate values.
use core::marker::PhantomData;

pub(super) trait Source: Copy + 'static {
    const ORDER: &'static [Self];
}

#[derive(Clone, Copy)]
pub(super) struct Sources<S>(u16, PhantomData<S>);

impl<S: Source> Sources<S> {
    pub(super) const fn new(bits: u16) -> Self {
        assert!(S::ORDER.len() <= u16::BITS as usize);
        assert!((bits as u32) < (1u32 << S::ORDER.len()));
        Self(bits, PhantomData)
    }
}

impl<S: Source> Iterator for Sources<S> {
    type Item = S;

    #[inline]
    fn next(&mut self) -> Option<S> {
        if self.0 == 0 {
            return None;
        }
        let index = self.0.trailing_zeros() as usize;
        self.0 &= self.0 - 1;
        Some(S::ORDER[index])
    }
}

// Rust does not yet dispatch a trait method in const evaluation. Expand
// just the projection so each source's `present` stays a const function.
macro_rules! project_sources {
    ($source:ty) => {
        crate::bytecode::op_table!(Sources::<$source>::new(0), op => {
            let mut mask = 0;
            let mut i = 0;
            while i < <$source>::ORDER.len() {
                if <$source>::ORDER[i].present(op) {
                    mask |= 1 << i;
                }
                i += 1;
            }
            Sources::<$source>::new(mask)
        })
    };
}
