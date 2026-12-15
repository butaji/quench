//! The name-shared cache sites the chunks of one program give out, so a name's loads share a site.

use crate::bytecode::Atom;

/// The name-shared cache sites (`NAME_SHARED_CACHE_SITES`) the chunks of one program gave out
/// after its load's, by access and atom, so a name's loads share one site across chunks.
pub(in crate::compile) struct ChunkNameSites {
    pub(super) sites: std::cell::RefCell<super::super::NameSharedSiteMap>,
    pub(super) next: std::cell::Cell<u16>,
}

impl ChunkNameSites {
    /// No site given out yet; the next is `next`, where the load stopped.
    pub(in crate::compile) fn new(next: u16) -> Self {
        Self {
            sites: Default::default(),
            next: std::cell::Cell::new(next),
        }
    }

    /// The site of `atom`'s `access`, given out on first use; the shared uncached one once all
    /// are given out.
    pub(in crate::compile) fn site(&self, access: super::super::NamedAccess, atom: Atom) -> u16 {
        let mut sites = self.sites.borrow_mut();
        if let Some(&site) = sites.get(&(access, atom.raw())) {
            return site;
        }
        let site = self.next.get();
        if site == crate::bytecode::SHARED_UNCACHED_SITE {
            return site;
        }
        self.next.set(site + 1);
        sites.insert((access, atom.raw()), site);
        site
    }
}
