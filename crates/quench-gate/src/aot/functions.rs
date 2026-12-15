//! The per-function instruction table of a measured analogue (`quench-gate --functions`): each
//! function of the AOT binary that the residual compiler named (`quench_residual_function_{index}_
//! {jsname}`) set against the C function that does the same work, both as callgrind's self
//! instructions. Each binary runs once under callgrind in its own directory.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use super::{fresh, ratios::PRECISION, row::Measured, row::Run};
use crate::{
    config::Config,
    ir::Ir,
    ir_budget::callgrind::{Dump, dumps},
    process,
};

/// The symbol prefix of a residual function, before its index.
const RESIDUAL_PREFIX: &str = "quench_residual_function_";
/// The separator between a residual's index and its JS name.
const INDEX_SEPARATOR: char = '_';
/// The indent of each table row under its ratio line.
const COLUMN: &str = "  ";
/// The printed rows of each list (paired, unpaired): the rest are counted, not listed.
const ROWS: usize = 20;
/// The valgrind tool that counts instructions per function.
const TOOL: &str = "--tool=callgrind";
/// The output file of each callgrind run: a numbered extension, which `dumps` reads.
const OUT_FILE: &str = "functions.out.1";
/// Where the AOT binary's callgrind output goes, under the row's directory.
const AOT_DIRECTORY: &str = "callgrind-aot";
/// Where the C binary's callgrind output goes, under the row's directory.
const C_DIRECTORY: &str = "callgrind-c";

/// One function's self instructions, by its callgrind name.
type Costs = BTreeMap<String, Ir>;

/// A residual function that has a C partner: its JS name, its instructions and the partner's.
#[derive(Debug, PartialEq, Eq)]
struct Paired {
    name: String,
    aot: Ir,
    c: Ir,
}

impl Paired {
    /// The instructions the residual spends beyond its partner.
    fn excess(&self) -> i128 {
        i128::from(self.aot.0) - i128::from(self.c.0)
    }
}

/// The JS name of a residual symbol: everything after its index. Another symbol has none.
fn js_name(symbol: &str) -> Option<&str> {
    let rest = symbol.strip_prefix(RESIDUAL_PREFIX)?;
    let (index, name) = rest.split_once(INDEX_SEPARATOR)?;
    (!index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit()) && !name.is_empty())
        .then_some(name)
}

/// A name without its underscores, in lower case: the form two names pair on.
fn folded(name: &str) -> String {
    name.chars()
        .filter(|character| *character != INDEX_SEPARATOR)
        .flat_map(char::to_lowercase)
        .collect()
}

/// The C function that does a residual's work: the one with the same name, else the one equal to
/// it ignoring case and underscores.
fn partner<'a>(js: &str, c: &'a Costs) -> Option<&'a str> {
    if let Some((name, _)) = c.get_key_value(js) {
        return Some(name);
    }
    let key = folded(js);
    c.keys()
        .find(|name| folded(name) == key)
        .map(String::as_str)
}

/// The residual functions of an AOT run, keyed by JS name. Two residuals of one name add up.
fn residuals(aot: &Costs) -> Costs {
    let mut residuals = Costs::new();
    for (symbol, count) in aot {
        if let Some(name) = js_name(symbol) {
            let slot = residuals.entry(name.to_owned()).or_default();
            *slot = *slot + *count;
        }
    }
    residuals
}

/// The residuals split by whether a C function pairs with them: paired ones by excess descending,
/// unpaired ones by their count descending.
fn split(residuals: &Costs, c: &Costs) -> (Vec<Paired>, Vec<(String, Ir)>) {
    let mut paired = Vec::new();
    let mut unpaired = Vec::new();
    for (name, &aot) in residuals {
        match partner(name, c) {
            Some(partner) => paired.push(Paired {
                name: name.clone(),
                aot,
                c: c[partner],
            }),
            None => unpaired.push((name.clone(), aot)),
        }
    }
    paired.sort_by_key(|row| Reverse(row.excess()));
    unpaired.sort_by_key(|(_, aot)| Reverse(*aot));
    (paired, unpaired)
}

/// The C instructions of the distinct C functions the paired residuals pair with.
fn c_paired_total(paired: &[Paired], c: &Costs) -> Ir {
    let partners: BTreeSet<&str> = paired
        .iter()
        .filter_map(|row| partner(&row.name, c))
        .collect();
    partners
        .into_iter()
        .fold(Ir::ZERO, |sum, name| sum + c[name])
}

/// `aot / c` at the ratio precision, or `-` when C spends nothing.
fn ratio(aot: Ir, c: Ir) -> String {
    if c.0 == 0 {
        "-".to_owned()
    } else {
        format!("{:.PRECISION$}x", aot.0 as f64 / c.0 as f64)
    }
}

/// The lines of one row's table: the top paired rows, the top unpaired rows, and the total.
fn render(paired: &[Paired], unpaired: &[(String, Ir)], c: &Costs) -> Vec<String> {
    let mut lines = Vec::new();
    for row in paired.iter().take(ROWS) {
        lines.push(format!(
            "{COLUMN}{} aot {} c {} {} excess {:+}",
            row.name,
            row.aot,
            row.c,
            ratio(row.aot, row.c),
            row.excess()
        ));
    }
    for (name, aot) in unpaired.iter().take(ROWS) {
        lines.push(format!("{COLUMN}{name} aot {aot} (no C function)"));
    }
    let residual = paired.iter().fold(Ir::ZERO, |sum, row| sum + row.aot)
        + unpaired.iter().fold(Ir::ZERO, |sum, (_, aot)| sum + *aot);
    lines.push(format!(
        "{COLUMN}residual functions {residual} Ir vs C paired functions {} Ir ({} rows paired, {} unpaired)",
        c_paired_total(paired, c),
        paired.len(),
        unpaired.len()
    ));
    lines
}

/// The self costs of one run of `run` under callgrind, its output in `directory`.
fn costs(config: &Config, run: &Run, directory: &Path) -> Result<Costs, String> {
    fresh(directory)?;
    let mut command = config.command(process::VALGRIND);
    command
        .arg(TOOL)
        .arg(format!(
            "--callgrind-out-file={}",
            directory.join(OUT_FILE).display()
        ))
        .arg(&run.binary)
        .args(&run.arguments);
    let finished = process::run(&mut command)?;
    if !finished.success {
        return Err(format!(
            "{} under callgrind failed:\n{}",
            run.binary.display(),
            finished.excerpt()
        ));
    }
    let mut found: Vec<Dump> = dumps(directory)?;
    match found.pop().filter(|_| found.is_empty()) {
        Some(dump) => Ok(dump.functions),
        None => Err(format!(
            "{}: expected one callgrind dump",
            directory.display()
        )),
    }
}

/// The function table of `measured`: its report lines, or why it has none. Callers report the
/// error and keep going, since the table is diagnostic.
pub(super) fn table(config: &Config, measured: &Measured) -> Result<Vec<String>, String> {
    let c = costs(config, &measured.c, &measured.directory.join(C_DIRECTORY))?;
    let aot = costs(
        config,
        &measured.aot,
        &measured.directory.join(AOT_DIRECTORY),
    )?;
    let (paired, unpaired) = split(&residuals(&aot), &c);
    Ok(render(&paired, &unpaired, &c))
}

#[cfg(test)]
mod tests;
