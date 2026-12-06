//! The argument registers of method sites, as each table of them reads them (`MethodArguments`).
use super::*;

impl MethodArguments for [MethodSite] {
    fn arguments(&self, site: usize) -> RegisterSet {
        self[site]
            .2
            .iter()
            .copied()
            .fold(RegisterSet::default(), |mask, register| {
                mask | register_bit(register)
            })
    }
}

impl MethodArguments for crate::compile::SiteTable<'_, MethodSite> {
    fn arguments(&self, site: usize) -> RegisterSet {
        self.as_slice().arguments(site)
    }
}

impl MethodArguments for crate::bytecode::ResidualProgram {
    fn arguments(&self, site: usize) -> RegisterSet {
        let site = &self.method_sites[site];
        let start = site.argument_start as usize;
        self.method_arguments[start..start + usize::from(site.argument_count)]
            .iter()
            .copied()
            .fold(RegisterSet::default(), |mask, register| {
                mask | register_bit(register)
            })
    }
}
