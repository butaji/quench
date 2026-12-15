//! Where a region's registers live: the pinned int32 and double webs (`Homes::pins`, `floats`), the int slots, and the tagged
//! frame slots of the rest; `Homes::place` gives a register's place.

use super::*;

/// Where the registers of the region live: pinned (int32 or double), int slots, or tagged
/// frame slots.
pub struct Homes {
    pub pins: Vec<Pin>,
    pub floats: Vec<Pin>,
    pub slots: Vec<Register>,
    /// The register of the activation each web belongs to, whose frame slot a web uses.
    orig: Vec<Register>,
}

impl Homes {
    /// The homes of the ranked int and double webs: a pin of each kind goes to the most named
    /// webs that do not clash with another web holding it, so webs with disjoint lifetimes share
    /// a pin; an int web with no pin takes an int slot.
    pub fn of(
        ints: &[Register],
        doubles: &[Register],
        orig: Vec<Register>,
        clash: &[Vec<usize>],
    ) -> Self {
        let (pins, slots) = colored::<PINNED>(ints, clash);
        let (floats, _) = colored::<PINNED_F>(doubles, clash);
        Self {
            pins,
            floats,
            slots,
            orig,
        }
    }

    /// The activation register that backs a web, shared by guards, spills and record holes.
    pub fn original(&self, web: Register) -> Register {
        self.orig[web.index()]
    }

    pub fn web_count(&self) -> usize {
        self.orig.len()
    }

    pub fn offset(&self, web: Register) -> u64 {
        u64::from(self.original(web).raw()) * SLOT
    }

    pub fn place(&self, register: Register) -> Place {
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

/// Assign the lowest free pin in rank order. A bit is set if any clashing web
/// holds that pin. Only assigned pins enter the mask.
fn colored<const LIMIT: usize>(ranked: &[Register], clash: &[Vec<usize>]) -> (Vec<Pin>, Vec<Register>) {
    const { assert!(LIMIT <= u64::BITS as usize) }
    let mut taken: Vec<Pin> = Vec::with_capacity(ranked.len().min(LIMIT));
    let mut left = Vec::new();
    for &web in ranked {
        let mut used = 0_u64;
        let conflicts = &clash[web.index()];
        if !conflicts.is_empty() {
            for &(pin, other) in &taken {
                if used & (1 << pin) == 0 && conflicts.contains(&other.index()) {
                    used |= 1 << pin;
                    if used.count_ones() as usize == LIMIT {
                        break;
                    }
                }
            }
        }
        let pin = used.trailing_ones() as usize;
        if pin < LIMIT {
            taken.push((pin, web));
        } else {
            left.push(web);
        }
    }
    (taken, left)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coloring_respects_rank_and_reuses_the_first_free_pin() {
        let order = [3, 0, 4, 2, 1].map(Register::from_raw);
        // Every undirected interference graph on five webs, including spills.
        for edges in 0..1_u16 << 10 {
            let mut clash = vec![Vec::new(); order.len()];
            let mut bit = 1;
            for i in 0..order.len() {
                for j in 0..i {
                    if edges & bit != 0 {
                        clash[i].push(j);
                        clash[j].push(i);
                    }
                    bit <<= 1;
                }
            }
            let (pins, slots) = colored::<2>(&order, &clash);
            let mut allocated = [None; 5];
            for web in order {
                let expected = (0..2).find(|&pin| {
                    !clash[web.index()].iter().any(|&other| allocated[other] == Some(pin))
                });
                let actual = pins.iter().find(|(_, w)| *w == web).map(|&(pin, _)| pin);
                assert_eq!(actual, expected);
                assert_eq!(slots.contains(&web), expected.is_none());
                allocated[web.index()] = actual;
            }
        }
    }
}
