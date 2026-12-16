//! Lifetimes as a lattice: `Register ⊑ Region(inner) ⊑ Region(outer) ⊑ Static ⊑ Heap`.
//! `x ⊑ y` reads "y outlives x", so `join` is the least lifetime that outlives both operands.
//! Regions form a forest: a child region dies before its parent.

/// Parent index of a root region.
const NO_PARENT: u32 = u32::MAX;
/// Depth of a root region.
const ROOT_DEPTH: u32 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RegionId(pub u32);

impl RegionId {
    fn ix(self) -> usize {
        self.0 as usize
    }
}

/// Flat region forest: one parent entry and one depth entry per region.
#[derive(Debug, Default)]
pub struct Regions {
    parents: Vec<u32>,
    depths: Vec<u32>,
}

impl Regions {
    pub fn new_root(&mut self) -> RegionId {
        self.push(NO_PARENT, ROOT_DEPTH)
    }

    pub fn child(&mut self, parent: RegionId) -> RegionId {
        let depth = self.depths[parent.ix()] + 1;
        self.push(parent.0, depth)
    }

    pub fn parent(&self, region: RegionId) -> Option<RegionId> {
        let parent = self.parents[region.ix()];
        (parent != NO_PARENT).then_some(RegionId(parent))
    }

    /// `a` is `b` or an ancestor of `b`.
    pub fn outlives(&self, a: RegionId, b: RegionId) -> bool {
        let mut cursor = Some(b);
        while let Some(region) = cursor {
            if region == a {
                return true;
            }
            cursor = self.parent(region);
        }
        false
    }

    /// Nearest region that is an ancestor-or-self of both, if the two share a tree.
    fn common_ancestor(&self, a: RegionId, b: RegionId) -> Option<RegionId> {
        let (mut x, mut y) = (a, b);
        while self.depths[x.ix()] > self.depths[y.ix()] {
            x = self.parent(x)?;
        }
        while self.depths[y.ix()] > self.depths[x.ix()] {
            y = self.parent(y)?;
        }
        while x != y {
            x = self.parent(x)?;
            y = self.parent(y)?;
        }
        Some(x)
    }

    fn push(&mut self, parent: u32, depth: u32) -> RegionId {
        let id = RegionId(self.parents.len() as u32);
        self.parents.push(parent);
        self.depths.push(depth);
        id
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lifetime {
    /// Never leaves the block's registers; never allocated.
    Register,
    /// Lives no longer than the region; freed with the region's arena.
    Region(RegionId),
    /// Lives for the whole program.
    Static,
    /// Anything else: collected by the GC.
    Heap,
}

/// `a` lives at least as long as `b`.
pub fn outlives(a: Lifetime, b: Lifetime, regions: &Regions) -> bool {
    match a {
        Lifetime::Heap => true,
        Lifetime::Static => b != Lifetime::Heap,
        Lifetime::Register => b == Lifetime::Register,
        Lifetime::Region(ra) => match b {
            Lifetime::Register => true,
            Lifetime::Region(rb) => regions.outlives(ra, rb),
            Lifetime::Static | Lifetime::Heap => false,
        },
    }
}

/// The least lifetime that outlives both `a` and `b`. Two regions in different trees have
/// no common region; the least lifetime that outlives both is `Static`.
pub fn join(a: Lifetime, b: Lifetime, regions: &Regions) -> Lifetime {
    match (a, b) {
        (Lifetime::Region(x), Lifetime::Region(y)) => regions
            .common_ancestor(x, y)
            .map_or(Lifetime::Static, Lifetime::Region),
        _ if outlives(a, b, regions) => a,
        _ => b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tree {
        regions: Regions,
        root: RegionId,
        inner: RegionId,
        grand: RegionId,
        sibling: RegionId,
        other_root: RegionId,
    }

    fn tree() -> Tree {
        let mut regions = Regions::default();
        let root = regions.new_root();
        let inner = regions.child(root);
        let grand = regions.child(inner);
        let sibling = regions.child(root);
        let other_root = regions.new_root();
        Tree {
            regions,
            root,
            inner,
            grand,
            sibling,
            other_root,
        }
    }

    fn every(t: &Tree) -> Vec<Lifetime> {
        vec![
            Lifetime::Register,
            Lifetime::Region(t.root),
            Lifetime::Region(t.inner),
            Lifetime::Region(t.grand),
            Lifetime::Region(t.sibling),
            Lifetime::Region(t.other_root),
            Lifetime::Static,
            Lifetime::Heap,
        ]
    }

    #[test]
    fn region_outlives_follows_ancestry() {
        let t = tree();
        assert!(t.regions.outlives(t.root, t.grand));
        assert!(t.regions.outlives(t.inner, t.inner));
        assert!(!t.regions.outlives(t.grand, t.root));
        assert!(!t.regions.outlives(t.inner, t.sibling));
        assert!(!t.regions.outlives(t.root, t.other_root));
    }

    #[test]
    fn parent_of_root_is_none() {
        let t = tree();
        assert_eq!(t.regions.parent(t.root), None);
        assert_eq!(t.regions.parent(t.grand), Some(t.inner));
    }

    #[test]
    fn join_of_nested_regions_is_the_outer_one() {
        let t = tree();
        let (r, i, g) = (
            Lifetime::Region(t.root),
            Lifetime::Region(t.inner),
            Lifetime::Region(t.grand),
        );
        assert_eq!(join(i, g, &t.regions), i);
        assert_eq!(join(g, r, &t.regions), r);
    }

    #[test]
    fn join_of_siblings_is_their_parent() {
        let t = tree();
        let joined = join(
            Lifetime::Region(t.inner),
            Lifetime::Region(t.sibling),
            &t.regions,
        );
        assert_eq!(joined, Lifetime::Region(t.root));
    }

    #[test]
    fn join_of_unrelated_regions_is_static() {
        let t = tree();
        let joined = join(
            Lifetime::Region(t.root),
            Lifetime::Region(t.other_root),
            &t.regions,
        );
        assert_eq!(joined, Lifetime::Static);
    }

    #[test]
    fn join_with_static_and_heap() {
        let t = tree();
        let g = Lifetime::Region(t.grand);
        assert_eq!(join(g, Lifetime::Static, &t.regions), Lifetime::Static);
        assert_eq!(join(Lifetime::Static, g, &t.regions), Lifetime::Static);
        assert_eq!(join(g, Lifetime::Heap, &t.regions), Lifetime::Heap);
    }

    #[test]
    fn register_is_bottom() {
        let t = tree();
        for x in every(&t) {
            assert_eq!(join(Lifetime::Register, x, &t.regions), x);
            assert_eq!(join(x, Lifetime::Register, &t.regions), x);
        }
    }

    #[test]
    fn join_is_idempotent_and_commutative() {
        let t = tree();
        let all = every(&t);
        for &a in &all {
            assert_eq!(join(a, a, &t.regions), a);
            for &b in &all {
                assert_eq!(join(a, b, &t.regions), join(b, a, &t.regions));
            }
        }
    }

    #[test]
    fn join_is_associative() {
        let t = tree();
        let all = every(&t);
        for &a in &all {
            for &b in &all {
                for &c in &all {
                    let left = join(join(a, b, &t.regions), c, &t.regions);
                    let right = join(a, join(b, c, &t.regions), &t.regions);
                    assert_eq!(left, right);
                }
            }
        }
    }

    #[test]
    fn join_is_the_least_upper_bound() {
        let t = tree();
        let all = every(&t);
        for &a in &all {
            for &b in &all {
                let j = join(a, b, &t.regions);
                assert!(outlives(j, a, &t.regions));
                assert!(outlives(j, b, &t.regions));
                for &u in &all {
                    if outlives(u, a, &t.regions) && outlives(u, b, &t.regions) {
                        assert!(outlives(u, j, &t.regions), "{u:?} bounds {a:?},{b:?} but not {j:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn outlives_is_reflexive_and_transitive() {
        let t = tree();
        let all = every(&t);
        for &a in &all {
            assert!(outlives(a, a, &t.regions));
            for &b in &all {
                for &c in &all {
                    if outlives(a, b, &t.regions) && outlives(b, c, &t.regions) {
                        assert!(outlives(a, c, &t.regions));
                    }
                }
            }
        }
    }

    #[test]
    fn outlives_orders_the_lattice() {
        let t = tree();
        let g = Lifetime::Region(t.grand);
        assert!(outlives(Lifetime::Heap, Lifetime::Static, &t.regions));
        assert!(outlives(Lifetime::Static, g, &t.regions));
        assert!(!outlives(g, Lifetime::Static, &t.regions));
        assert!(!outlives(Lifetime::Register, g, &t.regions));
        assert!(outlives(g, Lifetime::Register, &t.regions));
    }
}
