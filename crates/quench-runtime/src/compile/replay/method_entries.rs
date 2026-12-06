/// The written method sites of a replay, each with the program's flattened site it loaded (a
/// replay keeps no method-site table of its own).
pub(super) fn method_site_entries(
    compiler: &crate::compile::Compiler<'_>,
    program: &crate::bytecode::ResidualProgram,
    entries: &mut Vec<(&'static str, usize, String, String)>,
) {
    for (index, value) in compiler.sites.method_sites.written() {
        let loaded = program.method_sites.get(index).map_or_else(
            || "<none>".to_owned(),
            |site| {
                let start = site.argument_start as usize;
                let arguments = program.method_arguments
                    [start..start + usize::from(site.argument_count)]
                    .to_vec();
                format!(
                    "{:?}",
                    (site.atom, site.cache_site, arguments, site.receiver_path.get())
                )
            },
        );
        entries.push(("method_sites", index, format!("{value:?}"), loaded));
    }
}
