//! The memory trace's report of a program's lowered functions and the sites they use
//! (`profile-memory`): each function is lowered for the report when it lowers only at load.

use super::*;

impl Compiler<'_> {
    /// Reports the lowered functions and the sites they use to the memory trace.
    pub(super) fn report_lowered_functions(
        &self,
        functions: &[Option<BcFunction>],
        released: &ReleasedFunctions,
        lower_at_load: bool,
        undefined_constant: u32,
    ) {
        if crate::trace::Channel::Memory.on() && released.is_empty() {
            let records = self.report_records(functions, lower_at_load, undefined_constant);
            register_profile::report(
                &records,
                self.sites.method_sites.as_slice(),
                self.sites.field_sites.as_slice(),
                self.sites.superinstructions.as_slice(),
            );
        }
    }

    /// The functions the memory trace reports, each lowered for it when it lowers at load only.
    fn report_records(
        &self,
        functions: &[Option<BcFunction>],
        lower_at_load: bool,
        undefined_constant: u32,
    ) -> Vec<BcFunction> {
        functions
            .iter()
            .enumerate()
            .filter_map(|(id, function)| Some((id, function.clone()?)))
            .map(|(id, mut function)| {
                if !lowered_here(lower_at_load, id) {
                    lower_settled(
                        &mut function,
                        &LoweringTables {
                            object_sites: self.sites.object_sites.as_slice(),
                            methods: self.method_arguments(),
                            field_sites: self.sites.field_sites.as_slice(),
                            superinstructions: self.sites.superinstructions.as_slice(),
                            specialized: self.mode == SpecializationMode::Enabled,
                            undefined_constant,
                        },
                        |atom| self.atoms.get(atom),
                        &mut CompileScratch::default(),
                    );
                }
                function
            })
            .collect()
    }
}
