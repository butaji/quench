use super::*;

impl AtomPrefix for NativeJsCompiler {
    fn len(&self) -> usize {
        self.atoms.len()
    }
    fn name(&self, atom: Atom) -> &str {
        self.atoms.name(atom as usize)
    }
    fn find(&self, name: &str) -> Option<Atom> {
        self.index.get(name).copied()
    }
    fn table(&self) -> AtomTable {
        AtomTable::shared(self.atoms.clone(), self.atoms.len())
    }
    fn specialized(&self) -> bool {
        self.specialized
    }
    fn native_source_requests(&self) -> Option<&RefCell<BTreeSet<NativeSourceKey>>> {
        self.source_requests.as_ref()
    }
    fn native_global_script_calls(&self) -> &[(String, String)] {
        &self.global_script_calls
    }
}
