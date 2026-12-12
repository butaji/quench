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

/// Flat slice pair adapter implementing `MethodArguments` for `ProgramBuilder` optimization.
pub(crate) struct FlatMethods<'a>(
    pub(crate) &'a [crate::bytecode::MethodSite],
    pub(crate) &'a [Register],
);

impl MethodArguments for FlatMethods<'_> {
    fn arguments(&self, site: usize) -> RegisterSet {
        method_site_arguments(self.0, self.1, site)
    }
}

impl MethodArguments for crate::bytecode::ResidualProgram {
    fn arguments(&self, site: usize) -> RegisterSet {
        method_site_arguments(&self.method_sites, &self.method_arguments, site)
    }
}

fn method_site_arguments(
    sites: &[crate::bytecode::MethodSite],
    arguments: &[Register],
    site: usize,
) -> RegisterSet {
    let entry = &sites[site];
    let start = entry.argument_start as usize;
    arguments[start..start + usize::from(entry.argument_count)]
        .iter()
        .copied()
        .fold(RegisterSet::default(), |mask, register| {
            mask | register_bit(register)
        })
}
