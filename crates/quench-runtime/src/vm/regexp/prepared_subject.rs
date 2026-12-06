//! Prepared subjects: the matcher subject a string's searches run over, shared through the recent-subject cache.

use super::*;

/// Recently matched strings whose prepared subjects are kept (`Vm::regexp_subject`): a
/// scanner's input plus the few strings it tests between matches.
const REGEXP_SUBJECT_CACHE_ENTRIES: usize = 4;

impl Vm {
    /// The prepared form of `input` for the searches of `matcher`. A subject keeps only the units it
    /// decodes, so one that decodes nothing is prepared in place; the others are found among the
    /// recently matched strings, so a scanner alternating matches with short-token checks keeps the
    /// decoding of its input.
    pub(super) fn regexp_subject(
        &mut self,
        input: &JsString,
        matcher: &quench_regexp::Regex,
    ) -> PreparedSubject {
        let flat = input.flat_unkept();
        let text = match &*flat {
            // A short subject is copied inline, so its decoding, at most a few units, is
            // never worth finding again.
            FlatUnits::Short(text) => {
                return PreparedSubject::Local(quench_regexp::Subject::short_ascii(text.as_str()));
            }
            FlatUnits::Ascii(_) | FlatUnits::AsciiSlice(_) | FlatUnits::Wide(_) => &*flat,
            // A matcher subject owns whole storage, so a run of shared storage is copied into
            // one, once per run (`SubjectCache::run`). Latin-1 text is widened there too: the
            // engine reads UTF-16 or ASCII subjects only.
            FlatUnits::WideSlice(_)
            | FlatUnits::WidePrefix(..)
            | FlatUnits::AsciiPrefix(..)
            | FlatUnits::Latin1(_)
            | FlatUnits::Latin1Prefix(..) => {
                return self.string_state.regexp_subjects.run(&flat);
            }
            FlatUnits::Parts(_) => {
                unreachable!("a string of parts is written out before it is read")
            }
        };
        self.whole_storage_prepared(text, matcher)
    }

    /// `regexp_subject` for text over whole storage: a subject that decodes nothing is built in place,
    /// and the cache's whole-storage entries are searched before a new one is made the most recent.
    fn whole_storage_prepared(
        &mut self,
        text: &FlatUnits,
        matcher: &quench_regexp::Regex,
    ) -> PreparedSubject {
        let fresh = || whole_storage_subject(text);
        if matcher.searches_undecoded(!matches!(text, FlatUnits::Wide(_))) {
            return PreparedSubject::Local(fresh());
        }
        // The cache is ordered by recency: a hit moves to the front, and a miss takes the
        // least recent entry's place, reusing its allocation when no match holds it.
        if let Some(position) = self.whole_subject_position(text) {
            self.string_state.regexp_subjects.whole[..=position].rotate_right(1);
            return PreparedSubject::Shared(Rc::clone(&self.string_state.regexp_subjects.whole[0]));
        }
        PreparedSubject::Shared(self.store_whole_subject(fresh))
    }

    /// The position of the whole-storage subject the cache holds for `text`, if any.
    fn whole_subject_position(&self, text: &FlatUnits) -> Option<usize> {
        self.string_state
            .regexp_subjects
            .whole
            .iter()
            .position(|subject| match text {
                FlatUnits::Wide(units) => subject.is_text_of(units),
                ascii => ascii
                    .shared_ascii()
                    .is_some_and(|(text, range)| subject.is_ascii_text_of(text, &range)),
            })
    }

    /// Makes the subject `fresh` builds the most recent whole-storage entry, reusing the least
    /// recent entry's allocation when no match holds it, and returns it.
    fn store_whole_subject(
        &mut self,
        fresh: impl FnOnce() -> quench_regexp::Subject,
    ) -> Rc<quench_regexp::Subject> {
        if self.string_state.regexp_subjects.whole.len() < REGEXP_SUBJECT_CACHE_ENTRIES {
            self.string_state
                .regexp_subjects
                .whole
                .push(Rc::new(fresh()));
        } else {
            let least_recent = self
                .regexp_subjects
                .whole
                .last_mut()
                .expect("the cache is full");
            match Rc::get_mut(least_recent) {
                Some(reused) => *reused = fresh(),
                None => *least_recent = Rc::new(fresh()),
            }
        }
        self.string_state.regexp_subjects.whole.rotate_right(1);
        Rc::clone(&self.string_state.regexp_subjects.whole[0])
    }
}

/// The matcher subject over the whole storage of `text`, which is not a short subject.
fn whole_storage_subject(text: &FlatUnits) -> quench_regexp::Subject {
    match text {
        // Wide storage always holds a non-ASCII unit (`FlatUnits::Wide`).
        FlatUnits::Wide(units) => quench_regexp::Subject::from_non_ascii(Rc::clone(units)),
        ascii => {
            let (text, range) = ascii.shared_ascii().expect("short subjects returned above");
            quench_regexp::Subject::from_ascii(Rc::clone(text), range)
        }
    }
}
