//! A local block must keep its recipe alive across recursive materialization.
use std::rc::Rc;

mod private {
    pub trait Sealed {}
    impl<T: Copy> Sealed for T {}
    impl<T> Sealed for super::Owned<T> {}
}

/// A recipe that can be retained without calling user code. Sealed because
/// even a custom Clone on a Copy type could demand the same block.
pub trait Snapshot: private::Sealed + Sized {
    fn snapshot(&self) -> Self;
}

impl<T: Copy> Snapshot for T {
    #[inline]
    fn snapshot(&self) -> Self {
        *self
    }
}

/// A non-copy recipe shared only while the block is cold or being built.
pub struct Owned<T>(Rc<T>);

impl<T> Owned<T> {
    pub fn new(source: T) -> Self {
        Self(Rc::new(source))
    }
}

impl<T> Snapshot for Owned<T> {
    fn snapshot(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<T> std::ops::Deref for Owned<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::Owned;
    use crate::lazy::{Block, Fresh, Lazy};
    use std::convert::Infallible;
    use std::rc::Rc;

    struct Recursive;

    impl Block for Recursive {
        type Source = Owned<String>;
        type Ready = usize;
        type Ctx<'c> = Option<&'c Lazy<Self>>;
        type Error = Infallible;

        fn materialize(text: &Self::Source, cell: Self::Ctx<'_>) -> Result<usize, Infallible> {
            if let Some(cell) = cell {
                cell.prefetch(None)?;
                assert_eq!(text.as_str(), "abc");
                return Ok(0);
            }
            Ok(text.len())
        }
    }

    #[test]
    fn nested_prefetch_releases_both_recipes_after_publication() {
        let source = Owned::new(String::from("abc"));
        let weak = Rc::downgrade(&source.0);
        let cell = Lazy::<Recursive>::new(source);
        assert_eq!(cell.peek(), None);
        let child = Lazy::<Recursive>::new(Owned::new(String::from("child")));
        assert_eq!(cell.get(Some(&child)), &0);
        assert_eq!(child.peek(), Some(&5));
        assert!(weak.upgrade().is_none());
        assert_eq!(cell.get(None), &0);
    }

    #[test]
    fn cold_recipes_do_not_enlarge_ready_pointer_cells() {
        assert_eq!(size_of::<Lazy<Fresh<Box<u32>>>>(), size_of::<usize>());
        assert_eq!(size_of::<Lazy<Recursive>>(), 2 * size_of::<usize>());
    }
}
