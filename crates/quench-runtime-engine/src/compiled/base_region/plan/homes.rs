//! Where a region's registers live: the pinned int32 and double webs (`Homes::pins`, `floats`), the int slots, and the tagged
//! frame slots of the rest; `Homes::place` gives a register's place.

use super::*;

/// Where the registers of the region live: pinned (int32 or double), int slots, or tagged
/// frame slots.
pub(crate) struct Homes {
    pub(crate) pins: Vec<Pin>,
    pub(crate) floats: Vec<Pin>,
    pub(crate) slots: Vec<Register>,
    /// The register of the activation each web belongs to, whose frame slot a web uses.
    pub(crate) orig: Vec<Register>,
}

impl Homes {
    /// The homes of the ranked int and double webs: a pin of each kind goes to the most named
    /// webs that do not clash with another web holding it, so webs with disjoint lifetimes share
    /// a pin; an int web with no pin takes an int slot.
    pub(crate) fn of(
        ints: &[Register],
        doubles: &[Register],
        orig: Vec<Register>,
        clash: &[Vec<usize>],
    ) -> Self {
        let (pins, slots) = colored(ints, PINNED, clash);
        let (floats, _) = colored(doubles, PINNED_F, clash);
        Self {
            pins,
            floats,
            slots,
            orig,
        }
    }

    pub(crate) fn place(&self, register: Register) -> Place {
        let find = |pins: &[Pin]| {
            pins.iter()
                .find(|(_, pinned)| *pinned == register)
                .map(|(pin, _)| *pin as u8)
        };
        if let Some(pin) = find(&self.pins) {
            return Place::Pin(pin);
        }
        if let Some(pin) = find(&self.floats) {
            return Place::PinF(pin);
        }
        if self.slots.contains(&register) {
            Place::MemInt
        } else {
            Place::Mem
        }
    }
}

/// Gives each web of `ranked`, most named first, the lowest of `limit` pins no clashing web
/// holds; the webs left without one are returned.
fn colored(ranked: &[Register], limit: usize, clash: &[Vec<usize>]) -> (Vec<Pin>, Vec<Register>) {
    let (mut taken, mut left): (Vec<Pin>, Vec<Register>) = (Vec::new(), Vec::new());
    for &web in ranked {
        let used: Vec<usize> = taken
            .iter()
            .filter(|(_, other)| clash[usize::from(web)].contains(&usize::from(*other)))
            .map(|(pin, _)| *pin)
            .collect();
        match (0..limit).find(|pin| !used.contains(pin)) {
            Some(pin) => taken.push((pin, web)),
            None => left.push(web),
        }
    }
    (taken, left)
}
