//! A shard reads only the modules its constituent steps select.
#[macro_use]
#[path = "../stencils/numeric_modules.rs"]
mod numeric_modules;

macro_rules! dependencies {
    ($($module:ident $label:literal $path:literal { $($kind:pat => $run:expr,)+ })+) => {
        #[derive(Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
        pub(super) struct Modules {
            heap: bool,
            numeric: bool,
            $($module: bool,)+
        }

        impl Family {
            /// JS module switches only add inputs. Discover each leaf once,
            /// including the numeric root with every numeric leaf.
            pub(super) fn components(self) -> Vec<Self> {
                let Self::Js(m) = self else { return vec![self] };
                let mut parts = Vec::new();
                if m.heap {
                    parts.push(Self::heap());
                }
                if m.numeric && !($(m.$module)||+) {
                    parts.push(Self::Js(Modules { numeric: true, ..Modules::default() }));
                }
                $(if m.$module {
                    parts.push(Self::Js(Modules { numeric: true, $module: true, ..Modules::default() }));
                })+
                parts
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
                    numeric: self.numeric || other.numeric,
                    $($module: self.$module || other.$module,)+
                }
            }

            fn names(self) -> impl Iterator<Item = &'static str> {
                [(self.numeric, "numeric"), (self.heap, "heap"), $((self.$module, $label),)+]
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

impl Family {
    pub(super) fn number(kind: u8) -> Self {
        Self::Js(Modules::number(kind))
    }

    pub(super) fn heap() -> Self {
        Self::Js(Modules {
            heap: true,
            ..Modules::default()
        })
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

    /// Emit the module selection for a discovery component or a complete shard.
    pub(super) fn args(self) -> Vec<String> {
        let select = |name: &str| ["--cfg".to_string(), format!("stencil_family=\"{name}\"")];
        match self {
            Self::Fixed => vec!["--cfg".to_owned(), "fixed_rows".to_owned()],
            Self::Js(parts) => parts.names().flat_map(select).collect(),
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
    let mixed = guard.join(add).join(Family::heap());
    assert_eq!(mixed.components(), [Family::heap(), add, guard]);
    assert_eq!(guard.join(Family::number(UNBOX)), guard);
    assert_eq!(mixed, Family::heap().join(add.join(guard)));
    assert_eq!(mixed.name(), "numeric_heap_arith_guard");
    assert_eq!(add.name(), "numeric_arith");
}

#[test]
fn discovery_components_recompose_every_selection() {
    use std::collections::BTreeSet;
    let leaves: BTreeSet<_> = (0..=u8::MAX).map(Family::number).collect();
    let mut selections = BTreeSet::from([Family::heap()]);
    for leaf in leaves {
        let joined: Vec<_> = selections.iter().map(|&f| f.join(leaf)).collect();
        selections.insert(leaf);
        selections.extend(joined);
    }
    for family in selections {
        let parts = family.components();
        assert_eq!(parts.iter().copied().reduce(Family::join), Some(family));
        for part in parts {
            assert_eq!(part.components(), [part]);
        }
    }
    for other in [Family::Fixed, Family::Call, Family::Regexp, Family::Wasm] {
        assert_eq!(other.components(), [other]);
    }
}
