//! Shared linker fragment discarding unwind tables on panic=abort Linux targets.

#[allow(dead_code)]
pub(crate) const DISCARD_UNWIND_TABLES: &str = "SECTIONS { /DISCARD/ : { *(.eh_frame) *(.eh_frame.*) *(.gcc_except_table) *(.gcc_except_table.*) } } INSERT AFTER .text;\n";
