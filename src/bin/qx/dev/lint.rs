//! `qx lint`: the single-source gate. One fact, one home: a repeated function body, constant,
//! QuenchCode definition, data constant, defprim name or repository path literal is a finding,
//! printed with the file and line of each copy. The thin suite runs this check too (tests/lint.rs).
//! The clippy redundancy lints are the workspace's `[lints.clippy]`, checked by `cargo clippy`.

mod paths;
mod qc;
mod rust;
mod sources;

use std::collections::BTreeMap;

use sources::Corpus;

/// A kind of repeated fact.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    Function,
    Constant,
    Define,
    Data,
    Defprim,
    Path,
}

impl Rule {
    fn name(self) -> &'static str {
        match self {
            Rule::Function => "duplicate-function",
            Rule::Constant => "duplicate-constant",
            Rule::Define => "duplicate-define",
            Rule::Data => "duplicate-data",
            Rule::Defprim => "duplicate-defprim",
            Rule::Path => "duplicate-path",
        }
    }
}

/// One copy of a fact: where it is written and the name it is written under.
pub struct Site {
    pub file: String,
    pub line: usize,
    pub name: String,
}

/// A group of copies the gate accepts, as typed data: the rule, a path prefix that one copy lies
/// under (with the name it is written under, when given) and the reason the copies are separate
/// facts or belong to another lane.
pub struct Exemption {
    pub rule: Rule,
    pub path: &'static str,
    pub name: Option<&'static str>,
    pub reason: &'static str,
}

/// The accepted copies. Each names the lane that owns the copy the gate would otherwise reject.
const EXEMPT: &[Exemption] = &[
    Exemption {
        rule: Rule::Constant,
        path: "qc-macro/",
        name: Some("EMIT"),
        reason: "qc-macro is a proc-macro crate that ql depends on, so it cannot import the compiler's constant",
    },
    Exemption {
        rule: Rule::Constant,
        path: "qc-macro/",
        name: Some("VARARGS"),
        reason: "qc-macro is a proc-macro crate that ql depends on, so it cannot import the compiler's constant",
    },
    Exemption {
        rule: Rule::Define,
        path: "qc/gen/",
        name: None,
        reason: "pure-mix lane: qc/gen is cogen output of qc-interp and lua-interp, and its source copies are in qc/mix-spec.qc",
    },
    Exemption {
        rule: Rule::Path,
        path: "src/qc/mix/",
        name: None,
        reason: "pure-mix lane: src/qc/mix/* owns the qc/mix-*.qc and qc/qc-interp.qc paths it loads",
    },
    Exemption {
        rule: Rule::Path,
        path: "src/qc/mix.rs",
        name: None,
        reason: "pure-mix lane: src/qc/mix.rs owns the qc/mix-*.qc paths it loads",
    },
];

/// Every fact seen so far, by rule and by what the fact says.
#[derive(Default)]
pub struct Findings(BTreeMap<(Rule, String), Vec<Site>>);

impl Findings {
    pub fn record(&mut self, rule: Rule, key: String, site: Site) {
        self.0.entry((rule, key)).or_default().push(site);
    }
}

/// The first line of `text` containing `needle`, 1-based.
pub fn line_containing(text: &str, needle: &str) -> Option<usize> {
    text.lines()
        .position(|line| line.contains(needle))
        .map(|at| at + 1)
}

pub fn command(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: qx lint".to_owned());
    }
    let corpus = Corpus::load()?;
    let mut findings = Findings::default();
    rust::scan(&corpus, &mut findings);
    qc::scan(&corpus, &mut findings);
    paths::scan(&corpus, &mut findings);
    report(&findings)
}

/// The exemption that accepts a group of copies, if one does.
fn exemption(rule: Rule, sites: &[Site]) -> Option<&'static Exemption> {
    EXEMPT.iter().find(|e| {
        e.rule == rule
            && sites.iter().any(|site| {
                site.file.starts_with(e.path) && e.name.is_none_or(|name| site.name == name)
            })
    })
}

/// Prints each repeated fact the exemptions do not accept; an error when there is one.
fn report(findings: &Findings) -> Result<(), String> {
    let mut repeated = 0;
    for ((rule, _), sites) in findings.0.iter().filter(|(_, sites)| sites.len() > 1) {
        if let Some(accepted) = exemption(*rule, sites) {
            println!("exempt {}: {}", rule.name(), accepted.reason);
            continue;
        }
        repeated += 1;
        println!(
            "{}: one fact, one home; {} copies",
            rule.name(),
            sites.len()
        );
        for site in sites {
            println!("  {}:{} {}", site.file, site.line, site.name);
        }
    }
    if repeated == 0 {
        println!("lint: clean");
        return Ok(());
    }
    Err(format!("lint: {repeated} repeated facts"))
}
