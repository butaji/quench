//! The compiled-matcher caches: the weak table of lazily compiled matchers and the VM's matcher cache.

use super::*;

/// Upper bound on cached compiled matchers. Compiled automata are the largest per-RegExp
/// allocation, so the cache is capped; reaching the cap drops every entry and recompiles on demand.
const REGEXP_MATCHER_CACHE_LIMIT: usize = 64;

/// The fewest entries a weak matcher table holds before its first sweep of dead ones.
const MATCHER_SWEEP_FLOOR: usize = 64;

/// How many times the entries of the last sweep a weak matcher table grows before its next sweep.
const MATCHER_SWEEP_GROWTH: usize = 2;

thread_local! {
    /// The matchers of RegExps that compile on first match (literals, snapshot patterns), by
    /// pattern and flags, held weakly: a program evaluated again (a module loaded per test, a
    /// bundle re-run) creates new literal sites whose patterns would each compile again while
    /// the previous evaluation's RegExps still hold theirs. JetStream 3 prismjs-startup-es6
    /// (2026-11-15) compiled its ~115 patterns once per iteration, 574 compiles holding ~1 MB of
    /// programs at peak. A weak entry keeps nothing alive; a matcher no RegExp holds compiles again.
    pub(super) static LAZY_MATCHERS: std::cell::RefCell<LazyMatchers> = std::cell::RefCell::default();
}

#[derive(Default)]
pub(super) struct LazyMatchers {
    by_pattern: rustc_hash::FxHashMap<(JsString, u8), std::rc::Weak<quench_regexp::Regex>>,
    /// Entries at the last sweep of dead ones; the next sweep waits for twice as many.
    swept: usize,
}

impl LazyMatchers {
    #[inline]
    pub(super) fn find(
        &self,
        source: &JsString,
        flags: RegExpFlags,
    ) -> Option<Rc<quench_regexp::Regex>> {
        self.by_pattern.get(&(source.clone(), flags.0))?.upgrade()
    }

    pub(super) fn insert(
        &mut self,
        source: &JsString,
        flags: RegExpFlags,
        matcher: &Rc<quench_regexp::Regex>,
    ) {
        if self.by_pattern.len() >= MATCHER_SWEEP_GROWTH * self.swept.max(MATCHER_SWEEP_FLOOR) {
            self.by_pattern
                .retain(|_, matcher| matcher.strong_count() > 0);
            self.swept = self.by_pattern.len();
        }
        self.by_pattern
            .insert((source.clone(), flags.0), Rc::downgrade(matcher));
    }
}

/// The matchers compiled for patterns and flags: the last `REGEXP_MATCHER_CACHE_LIMIT` held,
/// and every one a live RegExp still holds found weakly (`live`). With only the held ones, a
/// program that made more patterns than the limit emptied the cache and compiled each pattern
/// again for its next RegExp, while the RegExps of the earlier pass kept their copies alive:
/// jsdom-d3-startup held 4.1 MB of matchers at its peak, one set per retained iteration.
#[derive(Default)]
pub(in crate::vm) struct RegExpMatcherCache {
    by_source: rustc_hash::FxHashMap<JsString, Vec<(String, Rc<quench_regexp::Regex>)>>,
    entries: usize,
    live: rustc_hash::FxHashMap<(JsString, String), std::rc::Weak<quench_regexp::Regex>>,
    /// The size at which `live` drops its dead entries next.
    prune_live_at: usize,
}

impl RegExpMatcherCache {
    pub(super) fn find(&self, source: &JsString, flags: &str) -> Option<Rc<quench_regexp::Regex>> {
        self.by_source
            .get(source)
            .and_then(|matchers| {
                matchers
                    .iter()
                    .find_map(|(cached, matcher)| (cached == flags).then(|| Rc::clone(matcher)))
            })
            .or_else(|| {
                self.live
                    .get(&(source.clone(), flags.to_owned()))?
                    .upgrade()
            })
    }

    pub(super) fn insert(
        &mut self,
        source: &JsString,
        flags: &str,
        matcher: Rc<quench_regexp::Regex>,
    ) {
        if self.entries >= REGEXP_MATCHER_CACHE_LIMIT {
            self.by_source.clear();
            self.entries = 0;
        }
        if self.live.len() >= self.prune_live_at {
            self.live.retain(|_, matcher| matcher.strong_count() > 0);
            self.prune_live_at =
                (self.live.len() * MATCHER_SWEEP_GROWTH).max(REGEXP_MATCHER_CACHE_LIMIT);
        }
        self.live
            .insert((source.clone(), flags.to_owned()), Rc::downgrade(&matcher));
        self.by_source
            .entry(source.clone())
            .or_default()
            .push((flags.to_owned(), matcher));
        self.entries += 1;
    }

    pub(in crate::vm) fn clear(&mut self) {
        self.by_source.clear();
        self.entries = 0;
        self.live.clear();
        self.prune_live_at = 0;
    }
}
