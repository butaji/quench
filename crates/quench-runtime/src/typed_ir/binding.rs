//! Binding times and Ershov's division over them.

/// The Ershov division of a source fact. Location and Site fix an address or
/// feedback index, never the contents read from it. Stable is heap state that rarely
/// changes (a prototype's value, a shape's layout, a callee's identity): a specializer
/// folds it as a constant only under a code dependency, whose change retires the code
/// instead of a guard at each use (AGENTS.md, Execution laws 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingTime {
    Static,
    Location,
    Stable,
    Site,
    Dynamic,
}

/// Which binding times a specializer treats as known (Ershov's division).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Division {
    /// Build-time facts only: static inputs and storage locations. An AOT image
    /// with no frozen facts folds nothing else.
    Offline,
    /// Also Stable heap facts, each under a code dependency whose change retires
    /// the code, but no feedback site contents: the AOT image's whole-program
    /// division. The facts come from the closed program, not from a training run.
    Frozen,
    /// Also the contents of feedback sites, each behind a guard whose failure
    /// resumes the interpreter at the exact PC, and Stable heap facts under a
    /// code dependency: the JIT's regions.
    Online,
}

impl Division {
    pub const fn folds(self, time: BindingTime) -> bool {
        match time {
            BindingTime::Static | BindingTime::Location => true,
            BindingTime::Stable => matches!(self, Self::Frozen | Self::Online),
            BindingTime::Site => matches!(self, Self::Online),
            BindingTime::Dynamic => false,
        }
    }
}
