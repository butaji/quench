//! Only the worker compiling the entry may spend its unpaced page releases.
//! A cached wrapper or a failed parse can skip either or both callbacks.

use std::cell::Cell;

#[derive(Clone, Copy)]
pub(super) enum EntryCompile {
    Done,
    Analysis,
    CodeGeneration,
    Encoding,
}

thread_local! {
    static DUE: Cell<EntryCompile> = const { Cell::new(EntryCompile::Done) };
}

impl EntryCompile {
    pub(super) fn begin() {
        DUE.set(Self::Analysis);
    }

    pub(super) fn end() {
        DUE.set(Self::Done);
    }

    /// Code generation and encoding can follow earlier skipped phases directly.
    pub(super) fn advance(self) -> bool {
        match (DUE.get(), self) {
            (Self::Analysis, Self::Analysis) => DUE.set(Self::CodeGeneration),
            (Self::Analysis | Self::CodeGeneration, Self::CodeGeneration) => {
                DUE.set(Self::Encoding);
            }
            (Self::Analysis | Self::CodeGeneration | Self::Encoding, Self::Encoding) => {
                Self::end();
            }
            _ => return false,
        }
        true
    }
}

/// Restore the enclosing compilation even when no phase fired or the wrapper failed.
pub(super) fn scoped<T>(compile: impl FnOnce() -> T) -> T {
    struct Restore(EntryCompile);
    impl Drop for Restore {
        fn drop(&mut self) {
            DUE.set(self.0);
        }
    }
    let _restore = Restore(DUE.get());
    compile()
}

#[cfg(test)]
mod tests {
    use super::{EntryCompile::*, *};

    #[test]
    fn skipped_phases_do_not_escape() {
        scoped(EntryCompile::begin);
        assert!(!Analysis.advance());
        let failed = scoped(|| {
            EntryCompile::begin();
            assert!(Analysis.advance());
            Err::<(), _>("compile failed")
        });
        assert!(failed.is_err());
        assert!(!CodeGeneration.advance());
        assert!(!Encoding.advance());
    }

    #[test]
    fn nested_entry_restores_only_outstanding_phases() {
        scoped(|| {
            EntryCompile::begin();
            assert!(Analysis.advance());
            scoped(|| {
                EntryCompile::begin();
                assert!(CodeGeneration.advance());
                assert!(Encoding.advance());
                assert!(!Encoding.advance());
            });
            assert!(!Analysis.advance());
            assert!(CodeGeneration.advance());
            assert!(Encoding.advance());
            assert!(!Encoding.advance());
        });
    }

    #[test]
    fn another_worker_cannot_consume_entry_releases() {
        scoped(|| {
            EntryCompile::begin();
            std::thread::spawn(|| {
                assert!(!CodeGeneration.advance());
                assert!(!Encoding.advance());
            })
            .join()
            .unwrap();
            assert!(Analysis.advance());
            assert!(CodeGeneration.advance());
            assert!(Encoding.advance());
        });
    }
}
