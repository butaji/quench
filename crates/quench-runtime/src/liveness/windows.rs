//! Windowed liveness: a function wider than one register set is solved one window at a time.
//!
//! Liveness of each register is independent of the others, so the transfers over a window's
//! registers alone (`window_transfers`) yield that window's live sets exactly. The windows are
//! stored side by side per pc (`RegisterMasks::Windowed`).

use super::{
    MethodArguments, RegisterMasks, RegisterSet, Window, add_suspended_exception_roots,
    analyze_graph, window_transfers,
};
use crate::bytecode::{FieldSite, Function, Successors, Superinstruction};

/// The bytes one body's windowed masks may take.
///
/// Precise liveness costs `registers x pcs` bits however it is stored, so a very wide body
/// with many instructions has no compact precise form. At a 16 MiB budget an earley-boyer
/// function past 4096 registers took 14 MiB of masks with no score change; the budget is
/// 4 MiB so that such a body keeps one conservative all-live map (sound: every consumer
/// reads a missing per-pc entry as "no register proved dead"). This is the accepted
/// exhaustion behaviour: bodies whose precise tables fit stay precise, wider ones scan
/// their whole frame at a collection.
pub(crate) const MAX_MASK_BYTES: usize = 4 << 20;

/// Whether `windows` sets for `length` instructions exceed [`MAX_MASK_BYTES`].
fn over_budget(windows: usize, length: usize) -> bool {
    windows
        .checked_mul(length + 1)
        .and_then(|sets| sets.checked_mul(std::mem::size_of::<RegisterSet>()))
        .is_none_or(|bytes| bytes > MAX_MASK_BYTES)
}

/// Whether `function`'s root map is the conservative all-live one: its windows would exceed
/// the byte budget.
pub(crate) fn is_conservative(function: &Function, length: usize) -> bool {
    over_budget(
        usize::from(function.registers).div_ceil(RegisterSet::BITS as usize),
        length,
    )
}

/// The precise masks of a body past one set's width, or `None` past [`MAX_WINDOWS`].
pub(super) fn masked(
    function: &Function,
    methods: &(impl MethodArguments + ?Sized),
    fields: &[FieldSite],
    superinstructions: &[Superinstruction],
) -> Option<RegisterMasks> {
    let windows = usize::from(function.registers).div_ceil(RegisterSet::BITS as usize);
    let length = function.code.len();
    if over_budget(windows, length) {
        return None;
    }
    let successors = Successors::of_code(function);
    let mut masks = vec![RegisterSet::default(); (length + 1) * windows];
    for index in 0..windows {
        let window = Window::of(index);
        let transfers = window_transfers(function, window, methods, fields, superinstructions);
        let observable = parameter_mask(function, window);
        let mut live = analyze_graph(
            &transfers,
            successors.starts(),
            successors.targets(),
            successors.edges(),
            |_| observable,
        );
        add_suspended_exception_roots(function, &mut live);
        for (pc, set) in live.into_iter().enumerate() {
            masks[pc * windows + index] = set;
        }
    }
    Some(RegisterMasks::Windowed {
        windows: windows as u16,
        masks: masks.into_boxed_slice(),
    })
}

/// The parameter registers of `window` a body's liveness observes at its exit: none when its
/// legacy caller access is restricted.
pub(crate) fn parameter_mask(function: &Function, window: Window) -> RegisterSet {
    if function.has_restricted_legacy_caller_access() {
        RegisterSet::default()
    } else {
        function
            .local_registers
            .iter()
            .filter(|entry| entry.local < function.params)
            .fold(RegisterSet::default(), |mask, entry| {
                mask | window.bit(entry.register)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_MASK_BYTES, RegisterMasks, RegisterSet, over_budget};

    #[test]
    fn the_window_budget_admits_past_4096_registers_and_exhausts_safely() {
        // 4097 registers span 9 windows; a small body is far inside the budget.
        assert!(!over_budget(9, 10));
        // 9 windows of a 60K-instruction body exceed 4 MiB of sets.
        assert!(over_budget(9, 60_000));
        assert!(!over_budget(9, 7_000));
        assert_eq!(MAX_MASK_BYTES, 4 << 20);
        assert_eq!(std::mem::size_of::<RegisterSet>(), 64);
    }

    #[test]
    fn the_budget_fallback_is_a_sound_all_live_map() {
        // No per-pc entry: every consumer reads a register as conservatively live.
        let masks = RegisterMasks::Wide(Box::default());
        assert!(!masks.is_windowed());
        assert!(masks.get(0).is_none() && masks.live_at(0, 0).is_none());
    }
}
