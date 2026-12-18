//! The realms functions were created in other than the VM's main realm. A function record names
//! its realm by index here (`KindWords::realm`, zero for the main realm), so a function of another
//! realm needs no extras: one fact, kept where the function is. A marked function marks its realm
//! (`trace_function`); a collection frees the index of a realm no function or table kept.

use crate::snapshot::{Reader, SnapshotError, SnapshotResult, Writer};
use crate::value::Value;

#[derive(Default)]
pub(crate) struct FunctionRealms {
    /// The realm of index `i + 1`; `None` for a freed index.
    realms: Vec<Option<Value>>,
    free: Vec<u16>,
}

impl FunctionRealms {
    /// The index of `realm` (not the main realm), interned on first use.
    pub(crate) fn index_of(&mut self, realm: Value) -> u16 {
        if let Some(at) = self.realms.iter().position(|entry| *entry == Some(realm)) {
            return Self::index_at(at);
        }
        if let Some(index) = self.free.pop() {
            self.realms[usize::from(index) - 1] = Some(realm);
            return index;
        }
        self.realms.push(Some(realm));
        Self::index_at(self.realms.len() - 1)
    }

    fn index_at(at: usize) -> u16 {
        // Each live realm holds its own intrinsics, megabytes: 65,535 of them do not fit a heap.
        u16::try_from(at + 1).expect("at most u16::MAX realms name functions")
    }

    /// The realm of nonzero `index`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn realm(&self, index: u16) -> Value {
        self.realms[usize::from(index) - 1].expect("a live function names a live realm index")
    }

    /// Frees the index of each realm a collection found dead (`is_live`); a non-heap realm
    /// (an explicit null) stays.
    pub(crate) fn prune(&mut self, mut is_live: impl FnMut(Value) -> bool) {
        for (at, entry) in self.realms.iter_mut().enumerate() {
            if let Some(realm) = *entry
                && realm.heap_reference().is_some()
                && !is_live(realm)
            {
                *entry = None;
                self.free.push(Self::index_at(at));
            }
        }
    }

    pub(crate) fn clear(&mut self) {
        self.realms.clear();
        self.free.clear();
    }

    pub(crate) fn write(&self, writer: &mut Writer) {
        writer.u32(self.realms.len() as u32);
        for entry in &self.realms {
            writer.option_value(*entry);
        }
    }

    pub(crate) fn read(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let len = reader.u32()? as usize;
        if len > usize::from(u16::MAX) {
            return Err(SnapshotError("invalid snapshot function realm count".into()));
        }
        let mut realms = Vec::with_capacity(len);
        let mut free = Vec::new();
        for at in 0..len {
            let entry = reader.option_value()?;
            if entry.is_none() {
                free.push(Self::index_at(at));
            }
            realms.push(entry);
        }
        Ok(Self { realms, free })
    }
}

impl super::Heap {
    /// Frees the function realm indexes of the realms this collection swept.
    pub(crate) fn prune_function_realms(&mut self) {
        let mut realms = std::mem::take(&mut self.function_realms);
        realms.prune(|realm| self.is_live(realm));
        self.function_realms = realms;
    }
}
