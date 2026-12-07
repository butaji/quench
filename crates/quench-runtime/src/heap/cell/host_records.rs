//! Records the host and proxies keep beside a cell: brands, finalization and proxy kinds.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrivateBrand {
    pub home: Value,
    pub name: Atom,
}

#[quench_macros::test_visible]
#[derive(Clone, Debug)]
pub(crate) struct FinalizationEntry {
    pub target: WeakHandle,
    pub held: Value,
    pub token: Option<WeakHandle>,
}

#[quench_macros::test_visible]
#[derive(Clone, Debug, Default)]
pub(crate) struct FinalizationEntries(pub(crate) Vec<FinalizationEntry>);

impl std::ops::Deref for FinalizationEntries {
    type Target = Vec<FinalizationEntry>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for FinalizationEntries {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Internal methods installed by ProxyCreate, retained after target release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyKind {
    Object,
    Callable,
    Constructor,
    /// The host's [[IsHTMLDDA]] object (`Vm::is_html_dda`): callable, `typeof` "undefined", falsy and
    /// loosely equal to `null` and `undefined`. No `new Proxy` makes one.
    Undetectable,
}
