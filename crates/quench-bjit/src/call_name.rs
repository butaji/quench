//! The call rows' symbol grammar, shared by `call.rs` (which looks a row's stencil up by it) and
//! `build/call_rows.rs` (which names each row it generates): `build.rs` includes this file by path.

/// The receiver modes a direct row is built in, in the order of `call::ThisRow`'s variants.
pub const MODES: [&str; 3] = ["strict", "sloppy", "lexical"];

/// The symbol of a direct call row: `call_direct_a<argc>_<mode>[_unchecked][_window]`.
pub fn direct(argc: usize, mode: &str, checked: bool, window: bool) -> String {
    let check = if checked { "" } else { "_unchecked" };
    let window = if window { "_window" } else { "" };
    format!("call_direct_a{argc}_{mode}{check}{window}")
}

/// The symbol of the reload row of the pinned place with library code `place`.
pub fn reload(place: u8) -> String {
    format!("reload_{place}")
}
