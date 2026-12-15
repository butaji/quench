/// The most arguments a direct-call row passes (`call_direct_a0` .. `call_direct_a6` in quench-bjit); a call with more
/// takes the helper row. The one definition: the planner, the rows and the facts all read it from here.
pub const MAX_DIRECT_ARGC: usize = 6;

use core::num::NonZeroU8;

/// Only nonempty calls have a window-only row. Zero always uses the placed row.
#[derive(Clone, Copy)]
pub struct DirectArgs(Source);

#[derive(Clone, Copy)]
enum Source {
    Placed(u8),
    Window(NonZeroU8),
}

impl DirectArgs {
    #[inline]
    pub fn new(argc: u8, pinned: bool) -> Option<Self> {
        if usize::from(argc) > MAX_DIRECT_ARGC {
            return None;
        }
        Some(Self(match (pinned, NonZeroU8::new(argc)) {
            (false, Some(count)) => Source::Window(count),
            _ => Source::Placed(argc),
        }))
    }

    #[inline]
    pub fn parts(self) -> (u8, bool) {
        match self.0 {
            Source::Placed(count) => (count, true),
            Source::Window(count) => (count.get(), false),
        }
    }
}

#[test]
fn direct_arguments_are_bounded_and_canonical() {
    for argc in 0..=u8::MAX {
        for pinned in [false, true] {
            let actual = DirectArgs::new(argc, pinned).map(DirectArgs::parts);
            let expected =
                (usize::from(argc) <= MAX_DIRECT_ARGC).then_some((argc, pinned || argc == 0));
            assert_eq!(actual, expected);
        }
    }
}
