//! The row families a shard compiles one of: the cfgs that select each family's modules and the
//! name its shards go by.

/// The row families a shard compiles one of (`--cfg stencil_family`), so a shard's key holds only the sources its
/// family's rows read: the Wasm rows need the staged Wasm rules and the machine layer but none of the JS staged
/// dispatch, so an edit to a JS staged file leaves the Wasm shards cached and one to a Wasm rule the JS shards.
/// Numeric and heap rows pack together. Their join is Js, which enables both sets of entry points.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Family {
    /// The fixed rows (`FIXED_ROWS_SHARD`): entry points and helpers.
    Fixed,
    Numeric,
    Heap,
    Js,
    Wasm,
    /// The regexp rows (`stencils/regexp_rows.rs`), which read none of the JS or Wasm staged rules.
    Regexp,
    /// The call rows (`stencils/call_rows.rs`'s `direct_row!` and `reload_row!`, `build/call_rows.rs`): a direct row
    /// inlines the whole staged call path, ~110 MB and ~4 s of rustc each, so the 78 of them in the fixed shard
    /// made it 10.2 GB and 10 minutes alone, past what the box holds beside the engine's rustc.
    Call,
}

impl Family {
    /// Pack numeric and heap rows together to preserve the existing codegen unit boundaries.
    pub(super) fn group(self) -> Self {
        match self {
            Self::Numeric | Self::Heap => Self::Js,
            other => other,
        }
    }

    /// The least family covering two steps in one composition or shard.
    pub(super) fn join(self, other: Self) -> Self {
        if self == other {
            return self;
        }
        assert_eq!(self.group(), other.group(), "incompatible stencil families");
        self.group()
    }

    /// Mixed JS shards enable each constituent family using rustc's multi-valued cfg.
    /// Discovery and compilation receive exactly the same module selection.
    pub(super) fn args(self) -> Vec<String> {
        let cfg = match self {
            Family::Fixed => "fixed_rows".to_string(),
            Family::Js => {
                return [Self::Numeric, Self::Heap]
                    .into_iter()
                    .flat_map(Self::args)
                    .collect();
            }
            family => format!("stencil_family=\"{}\"", family.name()),
        };
        vec!["--cfg".to_string(), cfg]
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Family::Fixed => "fixed",
            Family::Numeric => "numeric",
            Family::Heap => "heap",
            Family::Js => "js",
            Family::Wasm => "wasm",
            Family::Regexp => "regexp",
            Family::Call => "call",
        }
    }
}

#[test]
fn javascript_join_enables_exactly_the_constituent_modules() {
    use Family::{Heap, Js, Numeric};
    let both = [Numeric.args(), Heap.args()].concat();
    for family in [Numeric, Heap, Js] {
        assert_eq!(family.join(family), family);
        assert_eq!(family.join(Js), Js);
        assert_eq!(Js.join(family), Js);
    }
    assert_eq!(Numeric.join(Heap).args(), both);
    assert_eq!(Heap.join(Numeric).args(), both);
    assert_ne!(Numeric.args(), Heap.args());
}
