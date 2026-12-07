//! The global names no binding holds, which a residual program reads as raising their ReferenceError (and `typeof`
//! as `"undefined"`): the standard and host globals are bound by name, and a realm proves the rest, only for the names
//! a solve reaches, so a program that declines first, or reads none, makes no realm.

std::thread_local! {
    /// The names `start` found the program reads that only a realm proves, each with whether no binding holds it
    /// once a solve reaches it.
    static UNPROVED: std::cell::RefCell<Vec<UnprovedName>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A name whose binding only the engine's realm proves (`probe`), proved when a solve first reaches it.
struct UnprovedName {
    atom: u32,
    name: String,
    unbound: Option<bool>,
}

/// Sets the names of `program` a realm proves, none proved yet, for an analysis of it; `Err` where the program reads a
/// global some binding holds that the residual does not model (`ops::host_name`), as a solve that reached the read
/// would decline (`ops::load_name`): declined here, before the solve, it costs a scan.
pub(super) fn start(program: &quench_runtime::ResidualProgram) -> Result<(), String> {
    let names = read_names(program);
    if let Some((_, name)) = names.iter().find(|(_, name)| bound(name)) {
        return Err(format!("the global {name:?}"));
    }
    let unproved = names
        .into_iter()
        .map(|(atom, name)| UnprovedName {
            atom,
            name,
            unbound: None,
        })
        .collect();
    UNPROVED.with(|cell| *cell.borrow_mut() = unproved);
    Ok(())
}

/// Whether global name `atom` is one no binding of the engine's realm holds.
pub(super) fn unbound(atom: u32) -> bool {
    UNPROVED.with(|cell| {
        let mut names = cell.borrow_mut();
        let Some(read) = names.iter_mut().find(|read| read.atom == atom) else {
            return false;
        };
        *read.unbound.get_or_insert_with(|| probe(&read.name))
    })
}

/// The names the program reads that the residual does not hold (`ops::host_name`), with their atoms.
fn read_names(program: &quench_runtime::ResidualProgram) -> Vec<(u32, String)> {
    let mut read: Vec<(u32, String)> = (0..program.function_count())
        .flat_map(|index| program.function(index).instructions().collect::<Vec<_>>())
        .filter(|instruction| instruction.op().loads_name())
        .filter_map(|instruction| {
            let atom = instruction.atom_index();
            let name: &str = program.atoms.get(atom as usize)?.as_ref();
            super::ops::host_name(name)
                .is_none()
                .then(|| (atom, name.to_owned()))
        })
        .collect();
    read.sort_unstable();
    read.dedup();
    read
}

/// Whether some binding holds the global `name` in every realm the engine runs a script in: a standard global
/// (`quench_runtime::vm::error::is_shared_binding`) or one a Node or web host provides (`HOST_ONLY_GLOBALS`). Whether
/// one holds any other name only the engine's realm proves (`probe`).
fn bound(name: &str) -> bool {
    quench_runtime::vm::error::is_shared_binding(name)
        || crate::aot::graph::globals::HOST_ONLY_GLOBALS.contains(&name)
}

/// Whether no binding of the engine's realm holds `name`: the edge proves it at the build, by reading it in a fresh
/// realm of the host the engine runs a script in, where the read raises a ReferenceError. A residual program never
/// writes a global (a global write is outside its forms), so the fact holds for its run.
fn probe(name: &str) -> bool {
    let Ok(host) = crate::NodeHost::new(vec!["quench".into()]).with_exec_argv(Vec::new()) else {
        return false;
    };
    let probe = format!(
        "try {{ {name}; }} catch (error) {{ if (error instanceof ReferenceError) throw 0; }}"
    );
    quench_runtime::Engine::specialize(&probe, "unbound").is_ok_and(|program| {
        quench_runtime::Runtime::new(host)
            .execute(&program)
            .is_err()
    })
}
