//! A shard reads only the modules its constituent steps select.
#[macro_use]
#[path = "../stencils/numeric_modules.rs"]
mod numeric_modules;

/// Array operations need the indexed frame's records and store barriers.
/// The stronger requirement therefore contains the weaker one.
#[derive(Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Elements {
    #[default]
    None,
    Indexed,
    Array,
}

macro_rules! dependencies {
    ($($module:ident $label:literal $path:literal { $($kind:pat => $run:expr,)+ })+) => {
        /// rustc validates the same leaf labels that dispatch and discovery consume.
        pub(super) const FAMILY_CFG: &str = concat!(
            r#"cfg(stencil_family, values("numeric", "#,
            $(stringify!($label), ", ",)+
            r#""heap", "element", "array", "staged", "wasm", "regexp", "call"))"#,
        );

        #[derive(Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
        pub(super) struct Modules {
            heap: bool,
            elements: Elements,
            staged: bool,
            numeric: bool,
            $($module: bool,)+
        }

        impl Family {
            pub(super) fn numeric_leaf(path: &std::path::Path) -> bool {
                $(path.ends_with(concat!("stencils/", $path)))||+
            }

            pub(super) fn javascript() -> Self {
                Self::Js(Modules { heap: true, elements: Elements::Array, staged: true, numeric: true, $($module: true,)+ })
            }

        }

        #[allow(non_camel_case_types)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(super) enum Leaf { $($module,)+ }

        impl Leaf {
            pub(super) const ALL: &[(Self, &str, &str)] = &[
                $((Self::$module, $label, $path),)+
            ];

            pub(super) fn enabled(self, family: Family) -> bool {
                let Family::Js(m) = family else { return false };
                match self { $(Self::$module => m.$module,)+ }
            }
        }

        impl Modules {
            fn number(kind: u8) -> Self {
                use super::library::*;
                let mut parts = Self { numeric: true, ..Self::default() };
                match kind {
                    $($($kind => parts.$module = true,)+)+
                    _ => {}
                }
                parts
            }

            fn join(self, other: Self) -> Self {
                Self {
                    heap: self.heap || other.heap,
                    elements: self.elements.max(other.elements),
                    staged: self.staged || other.staged,
                    numeric: self.numeric || other.numeric,
                    $($module: self.$module || other.$module,)+
                }
            }

            fn names(self) -> impl Iterator<Item = &'static str> {
                [
                    (self.numeric, "numeric"), (self.heap, "heap"),
                    (self.elements != Elements::None, "element"),
                    (self.elements == Elements::Array, "array"),
                    (self.staged, "staged"), $((self.$module, $label),)+
                ]
                    .into_iter().filter_map(|(active, name)| active.then_some(name))
            }
        }
    };
}
numeric_modules!(dependencies);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Family {
    Fixed,
    Js(Modules),
    Wasm,
    Regexp,
    Call,
}

/// One step has one entry point. Only composition can require several.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum HeapRoot {
    Heap,
    Element,
    Array,
    Staged,
}

impl HeapRoot {
    pub(super) fn of(kind: u8) -> Self {
        use super::library::*;
        match kind {
            STAGED_FIRST..=STAGED_LAST => Self::Staged,
            ARRAY_ROW | APPEND_ROW | LENGTH_ROW | TYPED_LENGTH_ROW => Self::Array,
            INDEX_ROW | STORE_ROW
            | TYPED_INDEX_ROW..=TYPED_INDEX_LAST | TYPED_STORE_ROW..=TYPED_STORE_LAST => Self::Element,
            _ => Self::Heap,
        }
    }
}

impl Family {
    pub(super) fn number(kind: u8) -> Self {
        Self::Js(Modules::number(kind))
    }

    pub(super) fn heap(kind: u8) -> Self {
        let root = HeapRoot::of(kind);
        Self::Js(Modules {
            heap: root == HeapRoot::Heap,
            elements: match root {
                HeapRoot::Element => Elements::Indexed,
                HeapRoot::Array => Elements::Array,
                HeapRoot::Heap | HeapRoot::Staged => Elements::None,
            },
            staged: root == HeapRoot::Staged,
            ..Modules::default()
        })
    }

    pub(super) fn machine_args() -> Vec<String> {
        [Self::Fixed, Self::Call, Self::javascript()]
            .into_iter()
            .flat_map(Self::args)
            .collect()
    }

    pub(super) fn numeric(self) -> bool {
        matches!(self, Self::Js(m) if m.numeric)
    }

    pub(super) fn uses_heap(self) -> bool {
        matches!(self, Self::Js(m) if m.heap)
    }

    pub(super) fn element(self) -> bool {
        matches!(self, Self::Js(m) if m.elements != Elements::None)
    }

    /// Exactly the indexed kernel, without the array or general heap modules.
    pub(super) fn indexed_only(self) -> bool {
        self == Self::heap(super::library::INDEX_ROW)
    }

    pub(super) fn array(self) -> bool {
        matches!(self, Self::Js(m) if m.elements == Elements::Array)
    }

    pub(super) fn staged(self) -> bool {
        matches!(self, Self::Js(m) if m.staged)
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
        !(m.heap || m.staged || m.elements == Elements::Array
            || m.relation || m.guard || m.control || m.window || m.truth)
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
    assert!(mixed.numeric() && mixed.uses_heap());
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
        let excluded: BTreeSet<_> = Leaf::ALL
            .iter()
            .filter(|(leaf, _, _)| !leaf.enabled(family))
            .map(|&(_, name, path)| (name, path))
            .collect();
        let missing = union
            .args()
            .into_iter()
            .filter(|arg| !family.args().contains(arg))
            .count();
        let roots = [family.numeric(), family.uses_heap(), family.element(), family.array(), family.staged()];
        assert_eq!(missing, excluded.len() + roots.iter().filter(|&&on| !on).count());
        for (name, _) in excluded {
            let flag = format!("stencil_family=\"{name}\"");
            assert!(union.args().contains(&flag));
            assert!(!family.args().contains(&flag));
        }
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
        Family::heap(APPEND_ROW), Family::heap(STAGED_FIRST),
    ] {
        assert!(!linear(branch.join(straight)));
        assert!(!linear(straight.join(branch)));
    }
    assert!(!linear(Family::javascript()));
}
