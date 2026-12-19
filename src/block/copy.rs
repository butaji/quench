//! A datum of one store made in another: what two VMs exchange, since a `Ref` names a node of
//! its own store only.

use super::{Blocks, Kind, Ref};

impl Blocks {
    /// The datum `r` of `from`, made in this store.
    pub fn copy(&mut self, from: &Blocks, r: Ref) -> Ref {
        match r.kind() {
            Kind::Node => {
                let base = self.base();
                for &x in from.items(r.payload()) {
                    let c = self.copy(from, x);
                    self.push(c);
                }
                self.close(base)
            }
            Kind::Sym => self.symbol(from.syms.bytes(r.payload())),
            Kind::Str => self.string(from.syms.bytes(r.payload())),
            Kind::Float | Kind::Wide => self.wide_ref(r.kind(), from.wide(r)),
            Kind::Int | Kind::Const => r,
        }
    }
}
