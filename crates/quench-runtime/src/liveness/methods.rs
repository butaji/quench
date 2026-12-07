//! The argument registers of method sites, as each table of them reads them (`MethodArguments`).
use super::*;

impl MethodArguments for [MethodSite] {
    fn arguments(&self, site: usize) -> &[Register] {
        &self[site].2
    }
}

impl MethodArguments for crate::bytecode::ResidualProgram {
    fn arguments(&self, site: usize) -> &[Register] {
        let site = &self.method_sites[site];
        let start = site.argument_start as usize;
        &self.method_arguments[start..start + usize::from(site.argument_count)]
    }
}
