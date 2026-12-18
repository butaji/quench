//! Environments of the evaluator: a chain of frames.
//!
//! An environment is `nil` (no frame) or `(parent name value name value ...)`. Binding makes one
//! frame over the environment, so it costs its own size, not the depth of the environment.

use smallvec::SmallVec;

use crate::kernel::Machine;
use crate::term::{Store, T};

/// Terms before the bindings of a frame: its parent.
const PARENT: usize = 1;
/// Terms of one binding: its name and its value.
const BINDING: usize = 2;

/// `env` extended with `name` bound to `value`.
#[inline]
pub fn bind(m: &mut Machine, env: T, name: T, value: T) -> T {
    m.store.list(&[env, name, value])
}

/// Frame terms kept inline: a closure of up to three parameters binds without a heap buffer.
const INLINE_FRAME: usize = PARENT + 3 * BINDING;

/// `env` extended with each name of the list `names` bound to `values[i]` in one frame: the last
/// one is innermost, as binding them one by one would make it.
pub fn bind_list(store: &mut Store, env: T, names: T, values: &[T]) -> T {
    let names = store.items(names).unwrap_or(&[]);
    let mut frame: SmallVec<[T; INLINE_FRAME]> = SmallVec::with_capacity(PARENT + BINDING * names.len());
    frame.push(env);
    for (&n, &v) in names.iter().zip(values) {
        frame.push(n);
        frame.push(v);
    }
    store.list(&frame)
}

/// The value `name` is bound to in the frames of `env`, innermost first.
#[inline]
pub fn local(store: &Store, name: T, mut env: T) -> Option<T> {
    while let Some(&[parent, ref binds @ ..]) = store.items(env) {
        if let Some(&[_, v]) = binds.chunks_exact(BINDING).rev().find(|pair| pair[0] == name) {
            return Some(v);
        }
        env = parent;
    }
    None
}
