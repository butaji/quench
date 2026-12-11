//! `JsStringInner`: the shared record behind a rope, a flat or a host string.

use super::*;

impl JsStringInner {
    pub(super) fn flat(units: FlatUnits) -> Self {
        let (length, ascii, narrow) = (units.view().len(), units.is_ascii(), units.is_narrow());
        Self {
            length: stored_length(length),
            ascii,
            narrow,
            compare_hash: std::cell::Cell::new(0),
            rope_reads: std::cell::Cell::new(0),
            flat: OnceCell::from(units),
            aside: UnsafeCell::new(None),
        }
    }

    /// Non-ASCII text of `length` units held as the UTF-8 `host` it was decoded from: its
    /// units are made from it when first read (`JsString::flattened`), and its host text
    /// needs no transcoding. UTF-8 text holds no lone surrogate, so the host text gives back
    /// exactly the units `host_string` would make from them.
    pub(super) fn decoded(host: Rc<str>, length: usize) -> Self {
        Self {
            length: stored_length(length),
            ascii: false,
            narrow: false,
            compare_hash: std::cell::Cell::new(0),
            rope_reads: std::cell::Cell::new(0),
            flat: OnceCell::new(),
            aside: UnsafeCell::new(Some(Rc::new(Aside::Host(host)))),
        }
    }

    /// The host text of decoded text whose units are not made yet (`decoded`).
    #[inline]
    pub(super) fn unflattened_host(&self) -> Option<&str> {
        if self.flat.get().is_some() {
            return None;
        }
        self.cached_host()
    }

    pub(super) fn concat(left: Rc<Self>, right: Rc<Self>) -> Self {
        Self {
            length: left.length.saturating_add(right.length),
            ascii: left.ascii && right.ascii,
            narrow: left.narrow && right.narrow,
            compare_hash: std::cell::Cell::new(0),
            rope_reads: std::cell::Cell::new(0),
            flat: OnceCell::new(),
            aside: UnsafeCell::new(Some(Rc::new(Aside::Rope(left, right)))),
        }
    }

    /// The halves of a string that is still a rope.
    #[inline]
    pub(super) fn halves(&self) -> Option<(Rc<Self>, Rc<Self>)> {
        // SAFETY: a shared read; the slot is written only while no reference into it is live
        // (`release_halves` and `host`'s first write below).
        match unsafe { (*self.aside.get()).as_deref() } {
            Some(Aside::Rope(left, right)) => Some((left.clone(), right.clone())),
            Some(Aside::Host(_)) | None => None,
        }
    }

    /// Drops the halves once the units are flat.
    pub(super) fn release_halves(&self) {
        // SAFETY: while the string is a rope nothing borrows into the slot (`halves` clones),
        // and no host text exists before flattening.
        unsafe {
            let slot = self.aside.get();
            if matches!((*slot).as_deref(), Some(Aside::Rope(..))) {
                *slot = None;
            }
        }
    }

    /// A flat `Wide` string's host text, if `host` has made it.
    #[inline]
    pub(super) fn cached_host(&self) -> Option<&str> {
        self.existing_host().map(|host| &**host)
    }

    /// A flat `Wide` string's host text, made by `make` on first use.
    pub(super) fn host(&self, make: impl FnOnce() -> Rc<str>) -> &Rc<str> {
        // SAFETY: the slot is written only while empty, when no reference into it exists; a
        // `Host` is never replaced, so the returned borrow stays valid for `&self`.
        unsafe {
            let slot = self.aside.get();
            if (*slot).is_none() {
                let host = make();
                charge_materialized_beside(host.len());
                *slot = Some(Rc::new(Aside::Host(host)));
            }
            match (*slot).as_deref() {
                Some(Aside::Host(host)) => host,
                Some(Aside::Rope(..)) | None => {
                    unreachable!("a flat string's aside is its host text")
                }
            }
        }
    }

    /// A flat `Wide` string's host text, if made.
    #[inline]
    pub(super) fn existing_host(&self) -> Option<&Rc<str>> {
        // SAFETY: as `host`: a made `Host` is never replaced.
        match unsafe { (*self.aside.get()).as_deref() } {
            Some(Aside::Host(host)) => Some(host),
            Some(Aside::Rope(..)) | None => None,
        }
    }

    /// A rope's host text joined from its parts' own host texts, without making its units:
    /// ASCII runs, decoded UTF-8 text and wide runs whose host text is already made. `None`
    /// when a part has no host text yet, or a wide part's ends could pair with a neighbour's
    /// surrogate (joining lossy texts would then differ from transcoding the joined units).
    pub(super) fn joined_host(self: &Rc<Self>) -> Option<String> {
        let mut text = String::with_capacity(self.length as usize);
        let mut pending = vec![self.clone()];
        while let Some(part) = pending.pop() {
            if let Some(units) = part.flat.get() {
                match units.view() {
                    // SAFETY: ASCII units are UTF-8.
                    Units::Ascii(bytes) => {
                        text.push_str(unsafe { std::str::from_utf8_unchecked(bytes) })
                    }
                    Units::Latin1(bytes) => text.push_str(&latin1_text(bytes)),
                    Units::Wide(units) => {
                        let host = part.cached_host()?;
                        let pairs_at_ends = units.first().is_some_and(|&u| {
                            (LOW_SURROGATE_START..=LOW_SURROGATE_END).contains(&u)
                        }) || units.last().is_some_and(|&u| {
                            (HIGH_SURROGATE_START..=HIGH_SURROGATE_END).contains(&u)
                        });
                        if pairs_at_ends {
                            return None;
                        }
                        text.push_str(host);
                    }
                }
                continue;
            }
            if let Some(host) = part.unflattened_host() {
                text.push_str(host);
                continue;
            }
            let (left, right) = part.halves()?;
            pending.push(right);
            pending.push(left);
        }
        Some(text)
    }

    /// Calls `visit` with each flat run of this string, in order.
    pub(super) fn for_each_run(self: &Rc<Self>, mut visit: impl FnMut(Units<'_>)) {
        let mut pending = vec![self.clone()];
        while let Some(part) = pending.pop() {
            if let Some(units) = part.flat.get() {
                visit(units.view());
                continue;
            }
            if let Some(host) = part.unflattened_host() {
                visit(Units::Wide(&wide_units(host, part.length as usize)));
                continue;
            }
            let (left, right) = part
                .halves()
                .expect("an unflattened string is a rope or decoded text");
            pending.push(right);
            pending.push(left);
        }
    }
}
