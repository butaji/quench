//! The terms of an image: what its runtime reads of the module it is linked from.

/// What an image's runtime reads of its module, beyond calling its functions.
#[derive(Default)]
pub struct ImageContract<'a> {
    /// The data record the defined functions' site table fills (`jit_backend::code_sites`), which the image's
    /// unwinder reads.
    pub sites: Option<usize>,
    /// The imports a leaf spliced into its callers may call (`inline_leaves`).
    pub safepoints: &'a [&'a str],
    /// Whether the runtime reads a frame only through its stack maps, never a slot by its offset: a slot nothing
    /// loads and no stack map lists is then unread, and its stores go (`jit_backend::compile_image_function`).
    pub frames_by_stack_maps: bool,
}
