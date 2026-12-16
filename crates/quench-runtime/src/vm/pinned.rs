//! A heap value whose address never changes while it lives: raw pointers into it stay valid
//! when the collection that owns it grows, and moving it moves one word.

/// `T` behind its own allocation, kept there for its address (see the module doc).
#[repr(transparent)]
#[derive(Debug, Default)]
pub struct Pinned<T>(Box<T>);

impl<T> Pinned<T> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn new(value: T) -> Self {
        Self(Box::new(value))
    }

    #[inline]
    pub fn into_box(self) -> Box<T> {
        self.0
    }
}

impl<T> From<Box<T>> for Pinned<T> {
    #[inline]
    fn from(value: Box<T>) -> Self {
        Self(value)
    }
}

impl<T> std::ops::Deref for Pinned<T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> std::ops::DerefMut for Pinned<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}
