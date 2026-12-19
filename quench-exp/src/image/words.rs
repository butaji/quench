//! The thread state a VM's startup sets outside the VM: per-thread cells that the image saves
//! beside the VM and the runtime puts back, each read and written as one word.

/// A cell: how its word is read, and how it is set.
pub type Word = (fn() -> u64, fn(u64));

macro_rules! words {
    ($($get:path => $set:path),* $(,)?) => {
        pub const WORDS: &[Word] = &[$(($get, $set)),*];
        pub const COUNT: usize = [$(stringify!($get)),*].len();
    };
}

words! {
    crate::lib::io::stdout_word => crate::lib::io::set_stdout_word,
    crate::qc::primitives::roots_word => crate::qc::primitives::set_roots_word,
    crate::qc::native::lua::program_word => crate::qc::native::lua::set_program_word,
    crate::qc::native::qc::program_word => crate::qc::native::qc::set_program_word,
    crate::qc::native::stdlib::program_word => crate::qc::native::stdlib::set_program_word,
}

/// The cells' words now.
pub fn save() -> [u64; COUNT] {
    std::array::from_fn(|i| (WORDS[i].0)())
}

pub fn restore(words: &[u64; COUNT]) {
    WORDS.iter().zip(words).for_each(|((_, set), &w)| set(w));
}
