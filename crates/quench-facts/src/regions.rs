//! The memory regions an effect set names, as the rows and the runtime count them.

/// The regions an effect holds one read and one write bit for: a region number is below this.
pub const REGION_SLOTS: u32 = 16;
