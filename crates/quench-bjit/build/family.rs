//! A shard reads only the modules its constituent steps select.
#[macro_use]
#[path = "../stencils/numeric_modules.rs"]
mod numeric_modules;

macro_rules! dependencies {
    ($($module:ident $label:literal $path:literal $dispatch:tt)+) => {
        dependencies! {
            [Heap heap, IcRead ic, IcStore ic_store, Known known, Read element_read, Store element_store, Array array, Staged staged,]
            $($module $label $path $dispatch)+
        }
    };
    ([$($root:ident $flag:ident,)+] $($module:ident $label:literal $path:literal { $($kind:pat => $run:expr,)+ })+) => {
        /// rustc validates the same leaf labels that dispatch and discovery consume.
        pub(super) const FAMILY_CFG: &str = concat!(
            r#"cfg(stencil_family, values("numeric", "#,
            $(stringify!($label), ", ",)+
            $("\"", stringify!($flag), "\", ",)+
            r#""element", "wasm", "regexp", "call"))"#,
        );

        /// One bit per independently selectable source. The shared element
        /// frame is derived from its consumers and cannot be set separately.
        #[allow(non_camel_case_types)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(super) enum Module { Numeric, $($root,)+ $($module,)+ }

        impl Module {
            pub(super) const ALL: &[(Self, &str)] = &[
                (Self::Numeric, "numeric"),
                $((Self::$root, stringify!($flag)),)+
                $((Self::$module, $label),)+
            ];
            pub(super) const LEAVES: &[(Self, &str)] = &[
                $((Self::$module, $path),)+
            ];
        }

        /// Each step selects one entry point. Composition can select several.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(super) enum HeapRoot { $($root,)+ }

        impl Family {
            pub(super) fn heap(kind: u8) -> Self {
                Self::Js(match HeapRoot::of(kind) {
                    $(HeapRoot::$root => Module::$root.bit(),)+
                })
            }

            /// A single heap step in a fused row requires the original LLVM unit.
            pub(super) fn numeric_only(self) -> bool {
                matches!(self, Self::Js(m) if m.has(Module::Numeric) $(&& !m.has(Module::$root))+)
            }

            pub(super) fn numeric_leaf(path: &std::path::Path) -> bool {
                $(path.ends_with(concat!("stencils/", $path)))||+
            }

            pub(super) fn number(kind: u8) -> Self {
                use super::library::*;
                let leaf = match kind {
                    $($($kind => Module::$module.bit(),)+)+
                    _ => Modules::default(),
                };
                Self::Js(Module::Numeric.bit().join(leaf))
            }
        }
    };
}
numeric_modules!(dependencies);

#[derive(Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) struct Modules(u32);

impl Module {
    const fn bit(self) -> Modules {
        Modules(1 << self as u8)
    }

    pub(super) fn enabled(self, family: Family) -> bool {
        matches!(family, Family::Js(m) if m.has(self))
    }
}

impl Modules {
    const ALL: Self = {
        assert!(Module::ALL.len() <= u32::BITS as usize);
        Self(u32::MAX >> (u32::BITS as usize - Module::ALL.len()))
    };

    pub(super) const fn one(module: Module) -> Self {
        module.bit()
    }

    pub(super) fn join(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub(super) fn selected(self, family: Family) -> bool {
        matches!(family, Family::Js(modules) if self.0 & modules.0 != 0)
    }

    fn has(self, module: Module) -> bool {
        self.0 & module.bit().0 != 0
    }

    fn element(self) -> bool {
        self.has(Module::Read) || self.has(Module::Store) || self.has(Module::Array)
    }

    fn names(self) -> impl Iterator<Item = &'static str> {
        Module::ALL.iter().filter_map(move |&(module, name)| self.has(module).then_some(name))
            .chain(self.element().then_some("element"))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Family {
    Fixed,
    Js(Modules),
    Wasm,
    Regexp,
    Call,
}

impl HeapRoot {
    pub(super) fn of(kind: u8) -> Self {
        use super::library::*;
        match kind {
            STAGED_FIRST..=STAGED_LAST => Self::Staged,
            ARRAY_ROW | APPEND_ROW | LENGTH_ROW | TYPED_LENGTH_ROW => Self::Array,
            INDEX_ROW | TYPED_INDEX_ROW..=TYPED_INDEX_LAST => Self::Read,
            STORE_ROW | TYPED_STORE_ROW..=TYPED_STORE_LAST => Self::Store,
            IC_GET_ROW
                | IC_GET_ARENA_ROW
                | IC_GET_PACKED_ROW
                | IC_GET_HOLDER_ROW => Self::IcRead,
            IC_SET_ROW | IC_SET_INT_ROW => Self::IcStore,
            IC_PROOF_ROW
                | IC_KNOWN_GET_ROW
                | IC_KNOWN_SET_ROW
                | IC_KNOWN_SET_INT_ROW
                | IC_KNOWN_SET_ADMITTED_ROW
                | IC_KNOWN_SET_INT_ADMITTED_ROW
                | IC_KNOWN_GET_FLAT_ROW
                | IC_KNOWN_SET_FLAT_ROW
                | IC_KNOWN_SET_INT_FLAT_ROW
                | IC_KNOWN_SET_FLAT_ADMITTED_ROW
                | IC_KNOWN_SET_INT_FLAT_ADMITTED_ROW => Self::Known,
            _ => Self::Heap,
        }
    }
}

impl Family {
    pub(super) fn javascript() -> Self {
        Self::Js(Modules::ALL)
    }

    pub(super) fn machine_args() -> Vec<String> {
        [Self::Fixed, Self::Call, Self::javascript()]
            .into_iter()
            .flat_map(Self::args)
            .collect()
    }

    pub(super) fn element(self) -> bool {
        matches!(self, Self::Js(m) if m.element())
    }

    /// Both access directions share the same codegen budget.
    pub(super) fn indexed_only(self) -> bool {
        let Self::Js(m) = self else { return false };
        let indexed = Module::Read.bit().join(Module::Store.bit());
        m != Modules::default() && m.join(indexed) == indexed
    }

    /// Pack all JS rows together to preserve codegen unit boundaries.
    pub(super) fn group(self) -> Self {
        match self {
            Self::Js(_) => Self::Js(Modules::default()),
            other => other,
        }
    }

    pub(super) fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Js(a), Self::Js(b)) => Self::Js(a.join(b)),
            _ => {
                assert_eq!(self, other, "incompatible stencil families");
                self
            }
        }
    }

    /// Only these modules can emit a taken edge. A shard without any of
    /// them compiles without the constructor or the third tail call.
    fn linear(self) -> bool {
        let Self::Js(m) = self else { return false };
        use Module::*;
        ![Heap, IcRead, IcStore, Known, Staged, Array, relation, guard, control, window, truth]
            .into_iter().any(|module| m.has(module))
    }

    /// Emit the module selection for a discovery component or a complete shard.
    pub(super) fn args(self) -> Vec<String> {
        let select = |name: &str| ["--cfg".to_string(), format!("stencil_family=\"{name}\"")];
        match self {
            Self::Fixed => vec!["--cfg".to_owned(), "fixed_rows".to_owned()],
            Self::Js(parts) => {
                let mut args: Vec<_> = parts.names().flat_map(select).collect();
                if self.linear() {
                    args.push("--cfg=stencil_linear".to_owned());
                }
                args
            }
            other => select(&other.name()).into(),
        }
    }

    pub(super) fn name(self) -> String {
        match self {
            Self::Fixed => "fixed".into(),
            Self::Js(parts) => parts.names().collect::<Vec<_>>().join("_"),
            Self::Wasm => "wasm".into(),
            Self::Regexp => "regexp".into(),
            Self::Call => "call".into(),
        }
    }
}

#[test]
fn javascript_join_enables_exactly_the_constituent_modules() {
    use super::library::{ADD, GUARD, UNBOX};
    let guard = Family::number(GUARD);
    let add = Family::number(ADD);
    let heap = Family::heap(super::library::FIELD_ROW);
    let mixed = guard.join(add).join(heap);
    assert!(Module::Numeric.enabled(mixed) && Module::Heap.enabled(mixed));
    assert_eq!(guard.join(Family::number(UNBOX)), guard);
    assert_eq!(mixed, heap.join(add.join(guard)));
    assert_eq!(mixed.name(), "numeric_heap_arith_guard");
    assert_eq!(add.name(), "numeric_arith");
}

#[test]
fn discovery_projects_every_module_selection() {
    use std::collections::BTreeSet;
    let roots = super::library::heap_library().into_iter().map(|c| Family::heap(c.0));
    let leaves: BTreeSet<_> = (0..=u8::MAX).map(Family::number).chain(roots).collect();
    let mut selections = BTreeSet::<Family>::new();
    for leaf in leaves {
        let joined: Vec<_> = selections.iter().map(|&f| f.join(leaf)).collect();
        selections.insert(leaf);
        selections.extend(joined);
    }
    for family in selections {
        let union = Family::javascript();
        assert_eq!(family.join(union), union);
        let args = family.args();
        for &(module, name) in Module::ALL {
            let flag = format!("stencil_family=\"{name}\"");
            assert_eq!(args.contains(&flag), module.enabled(family));
        }
        assert_eq!(args.contains(&r#"stencil_family="element""#.to_owned()), family.element());
    }
}

#[test]
fn a_taken_edge_in_any_component_keeps_the_full_successor_set() {
    use super::library::{ADD, APPEND_ROW, FIELD_ROW, GUARD, LT, STAGED_FIRST, TYPED_INDEX_ROW};
    let straight = Family::number(ADD).join(Family::heap(TYPED_INDEX_ROW));
    let linear = |family: Family| family.args().iter().any(|arg| arg == "--cfg=stencil_linear");
    assert!(linear(straight));
    for branch in [
        Family::number(LT), Family::number(GUARD), Family::heap(FIELD_ROW),
        Family::heap(APPEND_ROW), Family::heap(STAGED_FIRST), Family::heap(super::library::IC_GET_ROW),
        Family::heap(super::library::IC_KNOWN_GET_ROW),
    ] {
        assert!(!linear(branch.join(straight)));
        assert!(!linear(straight.join(branch)));
    }
    assert!(!linear(Family::javascript()));
}
