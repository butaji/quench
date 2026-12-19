//! QuenchCode copies, over every `.qc` file: a top-level definition whose form is identical to
//! another, a constant datum defined twice under any names, and a defprim name declared twice.
//! Forms compare by content hash in the one `Blocks` all files share.

use ql::block::{Blocks, Ref};

use super::sources::{Corpus, QcFile};
use super::{Findings, Rule, Site, line_containing};

/// A definition with fewer nodes is a one-line binding, whose repetition holds no knowledge.
const MIN_FORM_NODES: usize = 12;

pub fn scan(corpus: &Corpus, found: &mut Findings) {
    for file in &corpus.qc {
        for &form in &file.forms {
            scan_form(&corpus.blocks, file, form, found);
        }
    }
}

fn scan_form(blocks: &Blocks, file: &QcFile, form: Ref, found: &mut Findings) {
    let Some((head, args)) = blocks.form(form) else {
        return;
    };
    match head {
        "define" => scan_define(blocks, file, form, args, found),
        "defprim" => {
            if let Some(name) = args.first().and_then(|&name| blocks.sym(name)) {
                record(file, found, Rule::Defprim, name.to_owned(), head, name);
            }
        }
        _ => {}
    }
}

/// A definition: its whole form, and its datum when it binds a quoted constant.
fn scan_define(blocks: &Blocks, file: &QcFile, form: Ref, args: &[Ref], found: &mut Findings) {
    let Some(name) = defined_name(blocks, args) else {
        return;
    };
    if nodes(blocks, form) >= MIN_FORM_NODES {
        let key = format!("{:016x}", blocks.content_hash(form));
        record(file, found, Rule::Define, key, "define", name);
    }
    let datum = args.get(1).filter(|_| blocks.sym(args[0]).is_some());
    let datum = datum.and_then(|&value| blocks.quoted(value));
    if let Some(datum) = datum.filter(|&datum| blocks.list(datum).is_some()) {
        let key = format!("{:016x}", blocks.content_hash(datum));
        record(file, found, Rule::Data, key, "define", name);
    }
}

/// The name a `define` binds: `(define NAME value)`, or `(define (NAME params...) body)`.
fn defined_name<'b>(blocks: &'b Blocks, args: &[Ref]) -> Option<&'b str> {
    let &target = args.first()?;
    match blocks.list(target) {
        Some(items) => blocks.sym(*items.first()?),
        None => blocks.sym(target),
    }
}

/// The number of nodes in `r`, counting each atom as one.
fn nodes(blocks: &Blocks, r: Ref) -> usize {
    match blocks.list(r) {
        Some(items) => 1 + items.iter().map(|&item| nodes(blocks, item)).sum::<usize>(),
        None => 1,
    }
}

fn record(file: &QcFile, found: &mut Findings, rule: Rule, key: String, head: &str, name: &str) {
    let line = line_containing(&file.text, &format!("({head} {name}"))
        .or_else(|| line_containing(&file.text, &format!("({head} ({name}")))
        .unwrap_or(1);
    let site = Site {
        file: file.path.clone(),
        line,
        name: name.to_owned(),
    };
    found.record(rule, key, site);
}
