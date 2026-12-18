use super::{Module, is_row_name};
use rustc_hash::FxHashSet;
use siphasher::sip128::{Hasher128, SipHasher13};
use std::hash::Hasher;

const ANON_GUID_HEX_LENGTH: usize = 32;
const GUID_METADATA_WRAPPER_BYTES: usize = 2;

/// Project a combined module onto an exhaustive pair of disjoint row sets.
/// `None` means the module or partition is ambiguous and should use legacy keys.
pub fn paired_closures(
    ll: &str,
    left_rows: &[&str],
    right_rows: &[&str],
) -> Option<([u8; 16], [u8; 16])> {
    let module = Module::read(ll);
    if module.duplicate_item || module.duplicate_node {
        return None;
    }
    let (left, right) = partition_rows(&module, left_rows, right_rows)?;
    let domain = AnonDomain::read(&module)?;
    Some((
        closure_domain(module.clone(), &left, &right, &domain)?,
        closure_domain(module, &right, &left, &domain)?,
    ))
}

fn partition_rows<'a>(
    module: &Module<'a>,
    left_rows: &[&'a str],
    right_rows: &[&'a str],
) -> Option<(FxHashSet<&'a str>, FxHashSet<&'a str>)> {
    let actual: FxHashSet<&str> = module
        .items
        .iter()
        .filter(|(name, body)| is_row_name(name) && body.starts_with("define "))
        .map(|(&name, _)| name)
        .collect();
    let left: FxHashSet<_> = left_rows.iter().copied().collect();
    let right: FxHashSet<_> = right_rows.iter().copied().collect();
    if !valid_rows(left_rows, &left, &actual) || !valid_rows(right_rows, &right, &actual) {
        return None;
    }
    valid_partition(&left, &right, &actual).then_some((left, right))
}

fn valid_rows<'a>(input: &[&'a str], rows: &FxHashSet<&'a str>, actual: &FxHashSet<&str>) -> bool {
    !rows.is_empty() && rows.len() == input.len() && rows.iter().all(|name| actual.contains(name))
}

fn valid_partition(
    left: &FxHashSet<&str>,
    right: &FxHashSet<&str>,
    actual: &FxHashSet<&str>,
) -> bool {
    left.len() + right.len() == actual.len()
        && left.iter().all(|name| !right.contains(name))
        && actual
            .iter()
            .all(|name| left.contains(name) || right.contains(name))
}

/// Digest an individual input in the canonical paired-key domain.
pub fn closure_in_pair_domain(ll: &str) -> Option<[u8; 16]> {
    let module = Module::read(ll);
    if module.duplicate_item || module.duplicate_node {
        return None;
    }
    let roots: FxHashSet<&str> = module
        .items
        .iter()
        .filter(|(name, body)| is_row_name(name) && body.starts_with("define "))
        .map(|(&name, _)| name)
        .collect();
    let domain = AnonDomain::read(&module)?;
    closure_domain(module, &roots, &FxHashSet::default(), &domain)
}

pub(super) struct AnonDomain<'a> {
    names: FxHashSet<&'a str>,
}
impl<'a> AnonDomain<'a> {
    fn read(module: &Module<'a>) -> Option<Self> {
        let mut names = FxHashSet::default();
        let mut prefix: Option<&str> = None;
        for (&name, &body) in &module.items {
            if !is_anon_name(name) {
                continue;
            }
            if body.starts_with(&format!("@{name} = private unnamed_addr constant ")) {
                let current = name.rsplit_once('.')?.0;
                if prefix.is_some_and(|old| old != current) {
                    return None;
                }
                prefix = Some(current);
                names.insert(name);
            }
        }
        Some(Self { names })
    }
}

fn is_anon_name(name: &str) -> bool {
    let Some(tail) = name.strip_prefix("anon.") else {
        return false;
    };
    let Some((guid, ordinal)) = tail.split_once('.') else {
        return false;
    };
    guid.len() == ANON_GUID_HEX_LENGTH
        && guid
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && !ordinal.is_empty()
        && ordinal.bytes().all(|b| b.is_ascii_digit())
}

fn canonical_name<'a>(name: &'a str, domain: &AnonDomain<'_>) -> Option<std::borrow::Cow<'a, str>> {
    if !is_anon_name(name) {
        return Some(std::borrow::Cow::Borrowed(name));
    }
    if !domain.names.contains(name) {
        return None;
    }
    let ordinal = name.rsplit_once('.')?.1;
    Some(std::borrow::Cow::Owned(format!(
        "anon.00000000000000000000000000000000.{ordinal}"
    )))
}

fn canonicalize_anon(text: &str, domain: &AnonDomain<'_>) -> Option<String> {
    let mut output = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let global =
            body.starts_with("@anon.") && body.contains(" = private unnamed_addr constant ");
        let mut rewritten = String::with_capacity(body.len());
        let mut start = 0;
        for (at, _) in body.match_indices("@anon.") {
            if body[..at].contains(['"', ';']) {
                return None;
            }
            let name = super::read_name(&body[at + 1..]);
            if !is_anon_name(name) || !domain.names.contains(name) {
                return None;
            }
            rewritten.push_str(&body[start..at]);
            rewritten.push_str("@anon.00000000000000000000000000000000.");
            rewritten.push_str(name.rsplit_once('.')?.1);
            start = at + 1 + name.len();
        }
        rewritten.push_str(&body[start..]);
        if global {
            let marker = ", !guid !{!{i64 ";
            let at = rewritten.rfind(marker)?;
            let first = at + marker.len();
            let value = rewritten[first..].strip_suffix("}}")?;
            value.parse::<i64>().ok()?;
            rewritten.replace_range(first..rewritten.len() - GUID_METADATA_WRAPPER_BYTES, "0");
        }
        output.push_str(&rewritten);
        if line.ends_with('\n') {
            output.push('\n');
        }
    }
    Some(output)
}

fn closure_domain(
    module: Module<'_>,
    roots: &FxHashSet<&str>,
    forbidden: &FxHashSet<&str>,
    domain: &AnonDomain<'_>,
) -> Option<[u8; 16]> {
    let mut hash = SipHasher13::new();
    let ok = project_module(
        module,
        |name| roots.contains(name),
        |name| forbidden.contains(name),
        Some(domain),
        |s| hash.write(s.as_bytes()),
    );
    ok.then(|| hash.finish128().as_bytes())
}

pub(super) fn project_module<'a>(
    mut module: Module<'a>,
    is_root: impl Fn(&str) -> bool,
    is_forbidden: impl Fn(&str) -> bool,
    domain: Option<&AnonDomain<'_>>,
    mut emit: impl FnMut(&str),
) -> bool {
    let Some((next_module, mut reached)) = collect_reachable(module, is_root, is_forbidden) else {
        return false;
    };
    module = next_module;
    reached.sort_unstable_by_key(|&(name, _)| name);
    let mut open = Vec::new();
    for (item_name, body) in reached {
        if !emit_item(item_name, body, &module, &mut open, domain, &mut emit) {
            return false;
        }
    }
    true
}

fn collect_reachable<'a>(
    mut module: Module<'a>,
    is_root: impl Fn(&str) -> bool,
    is_forbidden: impl Fn(&str) -> bool,
) -> Option<(Module<'a>, Vec<(&'a str, &'a str)>)> {
    let mut reached: Vec<_> = module
        .items
        .extract_if(|name, body| is_root(name) && body.starts_with("define "))
        .collect();
    let mut next = 0;
    while let Some(&(_, body)) = reached.get(next) {
        for used in super::uses(body) {
            if is_forbidden(used) {
                return None;
            }
            if let Some(item) = module.items.remove_entry(used) {
                reached.push(item);
            }
        }
        next += 1;
    }
    Some((module, reached))
}

fn emit_item<'a>(
    name: &'a str,
    body: &'a str,
    module: &Module<'a>,
    open: &mut Vec<&'a str>,
    domain: Option<&AnonDomain<'_>>,
    emit: &mut impl FnMut(&str),
) -> bool {
    if let Some(domain) = domain {
        let Some(canonical) = canonical_name(name, domain) else {
            return false;
        };
        emit(&canonical);
    } else {
        emit(name);
    }
    emit("\n");
    let valid = match domain {
        Some(domain) => emit_domain_body(name, body, module, open, domain, emit),
        None => {
            module.expand(body, open, emit);
            true
        }
    };
    emit("\n");
    valid
}

fn emit_domain_body<'a>(
    name: &'a str,
    body: &'a str,
    module: &Module<'a>,
    open: &mut Vec<&'a str>,
    domain: &AnonDomain<'_>,
    emit: &mut impl FnMut(&str),
) -> bool {
    if domain.names.contains(name) {
        let mut expanded = String::new();
        module.expand(body, open, &mut |s| expanded.push_str(s));
        let Some(normalized) = canonicalize_anon(&expanded, domain) else {
            return false;
        };
        emit(&normalized);
        return true;
    }
    if body
        .lines()
        .any(|line| line.contains("@anon.") && line.contains('"'))
    {
        return false;
    }
    let mut valid = true;
    let mut write = |s: &'a str| {
        if s.contains("@anon.") {
            if let Some(normalized) = canonicalize_anon(s, domain) {
                emit(&normalized);
            } else {
                valid = false;
            }
        } else {
            emit(s);
        }
    };
    module.expand(body, open, &mut write);
    valid
}
