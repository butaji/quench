//! The VM's table of compiled RegExp matchers.

use super::*;

/// Upper bound on the matchers the table holds strongly. Compiled automata are the largest
/// per-RegExp allocation, so the strong set is capped; reaching the cap drops every entry and
/// recompiles on demand.
const REGEXP_MATCHER_CACHE_LIMIT: usize = 1024;

/// Number of strong matcher portions evicted together when `REGEXP_MATCHER_CACHE_LIMIT` fills.
const MATCHER_EVICT_DIVISOR: usize = 2;

/// The fewest entries the weak table holds before its first sweep of dead ones.
const MATCHER_SWEEP_FLOOR: usize = 256;

/// How many times the entries of the last sweep the weak table grows before its next sweep.
const MATCHER_SWEEP_GROWTH: usize = 2;

/// The compiled matchers of RegExps, by pattern and flags (the bits of `RegExpFlags`). One table
/// serves every RegExp of the VM: the matchers of constructed RegExps and those of literals and
/// snapshot patterns, which compile on first match.
///
/// A constructed RegExp's matcher is held strongly up to `REGEXP_MATCHER_CACHE_LIMIT` and found
/// weakly while any RegExp still holds it. With only the strong ones, a program that made
/// more patterns than the limit emptied the cache and compiled each pattern again for its next
/// RegExp, while the RegExps of the earlier pass kept their copies alive: jsdom-d3-startup held
/// 4.1 MB of matchers at its peak, one set per retained iteration.
///
/// A literal's matcher is held weakly only. A program evaluated again (a module loaded per test,
/// a bundle re-run) creates new literal sites whose patterns would each compile again while the
/// previous evaluation's RegExps still hold theirs, so the weak entry is what makes them share;
/// a weak entry keeps nothing alive, and a matcher no RegExp holds compiles again.
#[derive(Default)]
pub(crate) struct RegExpMatcherCache {
    /// Per pattern, its matchers by flags: a lookup hashes the pattern once and clones nothing.
    by_source: rustc_hash::FxHashMap<JsString, Vec<MatcherEntry>>,
    /// Entries holding their matcher strongly.
    held: usize,
    /// Entries in `by_source`; at `prune_at` the dead ones are dropped.
    entries: usize,
    prune_at: usize,
}

struct MatcherEntry {
    flags: RegExpFlags,
    matcher: std::rc::Weak<quench_regexp::Regex>,
    /// The strong hold of a constructed RegExp's matcher (`insert`).
    held: Option<Rc<quench_regexp::Regex>>,
}

impl RegExpMatcherCache {
    /// The matcher for `source` and `flags`, if the table holds one or a RegExp still holds it.
    pub(super) fn find(
        &self,
        source: &JsString,
        flags: RegExpFlags,
    ) -> Option<Rc<quench_regexp::Regex>> {
        let entry = self
            .by_source
            .get(source)?
            .iter()
            .find(|entry| entry.flags == flags)?;
        entry.held.clone().or_else(|| entry.matcher.upgrade())
    }

    /// Holds `matcher` strongly, as a constructed RegExp's, and weakly.
    pub(super) fn insert(
        &mut self,
        source: &JsString,
        flags: RegExpFlags,
        matcher: &Rc<quench_regexp::Regex>,
    ) {
        if self.held >= REGEXP_MATCHER_CACHE_LIMIT {
            let mut drop_budget = REGEXP_MATCHER_CACHE_LIMIT / MATCHER_EVICT_DIVISOR;
            let mut remaining = 0usize;
            for entry in self.by_source.values_mut().flatten() {
                if entry.held.is_some() {
                    if drop_budget > 0 {
                        entry.held = None;
                        drop_budget -= 1;
                    } else {
                        remaining += 1;
                    }
                }
            }
            self.held = remaining;
        }
        self.held += 1;
        self.enter(source, flags, matcher, Some(Rc::clone(matcher)));
    }

    /// Holds `matcher` weakly only, as a literal's: it lives while a RegExp holds it.
    pub(super) fn insert_weak(
        &mut self,
        source: &JsString,
        flags: RegExpFlags,
        matcher: &Rc<quench_regexp::Regex>,
    ) {
        self.enter(source, flags, matcher, None);
    }

    fn enter(
        &mut self,
        source: &JsString,
        flags: RegExpFlags,
        matcher: &Rc<quench_regexp::Regex>,
        held: Option<Rc<quench_regexp::Regex>>,
    ) {
        if self.entries >= self.prune_at {
            self.by_source.retain(|_, entries| {
                entries.retain(|entry| entry.held.is_some() || entry.matcher.strong_count() > 0);
                !entries.is_empty()
            });
            self.entries = self.by_source.values().map(Vec::len).sum();
            self.prune_at = (self.entries * MATCHER_SWEEP_GROWTH).max(MATCHER_SWEEP_FLOOR);
        }
        let entries = self.by_source.entry(source.clone()).or_default();
        let entry = MatcherEntry { flags, matcher: Rc::downgrade(matcher), held };
        match entries.iter_mut().find(|entry| entry.flags == flags) {
            Some(old) => {
                if old.held.is_some() {
                    if entry.held.is_none() {
                        return;
                    }
                    self.held -= 1;
                }
                *old = entry;
            }
            None => {
                entries.push(entry);
                self.entries += 1;
            }
        }
    }

    pub(in crate::vm) fn clear(&mut self) {
        *self = Self::default();
    }
}
