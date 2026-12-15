//! The interpreter's reads of the intrinsic-builtin fuses (`code_dependencies::IntactFuse`):
//! a use reads one fuse bit; the first use for a realm's holder, and the first after a layout
//! change of it, proves the fuse by one lookup.

use crate::vm::cache_dependents::HeldCache;
use quench_rows::SlotIndex;

use super::property_key::PropertyKey;
use super::iterators::IterationSource;
use super::*;
use crate::code_dependencies::{Expect, Found, FuseKey, IntactFuse};
use quench_edge::ShapeId;

impl IterationSource {
    pub(super) const COUNT: usize = Self::String as usize + 1;

    /// The source selects both dependencies and the memo that holds their proof.
    const fn fuses(self) -> [IntactFuse; 2] {
        use IntactFuse::*;
        match self {
            Self::Array => [ArrayIterator, ArrayIteratorNext],
            Self::String => [StringIterator, StringIteratorNext],
            Self::Set => [SetIterator, SetIteratorNext],
            Self::Map => [MapIterator, MapIteratorNext],
        }
    }
}

impl Vm {
    /// Whether `fuse` holds in the current realm: its holder keeps the key as an own data
    /// property holding the realm's intrinsic.
    #[inline(always)]
    pub(super) fn fuse_intact(&mut self, fuse: IntactFuse) -> bool {
        let holder = self.fuse_holder(fuse);
        self.fuse_intact_at(fuse, holder)
    }

    /// `fuse_intact` of `holder`, an object that may keep `fuse`'s method as the realm's own
    /// holder does. A foreign holder can still prove the fuse while it keeps the
    /// intrinsic as an own data property (`fuse_found`).
    pub(super) fn fuse_intact_at(&mut self, fuse: IntactFuse, holder: Value) -> bool {
        match self.heap.dependencies().fuses().intact(fuse, holder) {
            Some(intact) => intact,
            None => self.prove_fuse(fuse, holder),
        }
    }

    /// `fuse_intact_at` of `holder`, where the proof is recorded: a break of the fuse reaches
    /// whatever subscribes to it (`HeldCache`). An unwatched holder proves without a record.
    pub(super) fn fuse_recorded_at(&mut self, fuse: IntactFuse, holder: Value) -> bool {
        self.fuse_intact_at(fuse, holder)
            && self.heap.dependencies().fuses().intact(fuse, holder) == Some(true)
    }

    /// `fuse_recorded_at` of the current realm's holder of `fuse`.
    pub(super) fn fuse_recorded_intact(&mut self, fuse: IntactFuse) -> bool {
        let holder = self.fuse_holder(fuse);
        self.fuse_recorded_at(fuse, holder)
    }

    /// A foreign collection can supply its own iterator holder. The next method
    /// always comes from the realm's iterator prototype.
    pub(super) fn iteration_fuses_intact(&mut self, kind: IterationSource, holder: Option<Value>) -> bool {
        let [iterator, next] = kind.fuses();
        let key = (holder.unwrap_or_else(|| self.fuse_holder(iterator)), self.fuse_holder(next));
        if self.shape.iteration_fuses[kind as usize]
            .as_ref()
            .is_some_and(|held| held.with(|held| *held == key) == Some(true))
        {
            return true;
        }
        self.prove_iteration_fuses(kind, [(iterator, key.0), (next, key.1)])
    }

    /// `iteration_fuses_intact` past its memo: the proof, memoized where each fuse is recorded for its holder.
    #[cold]
    #[inline(never)]
    fn prove_iteration_fuses(&mut self, kind: IterationSource, pair: [(IntactFuse, Value); 2]) -> bool {
        let intact = pair.iter().all(|&(fuse, holder)| self.fuse_intact_at(fuse, holder));
        if intact && pair.iter().all(|&(fuse, holder)| self.heap.dependencies().fuses().intact(fuse, holder) == Some(true)) {
            let key = (pair[0].1, pair[1].1);
            self.shape.iteration_fuses[kind as usize] =
                HeldCache::fuses(key, &[pair[0].0, pair[1].0]);
        }
        intact
    }

    /// The current realm's object that holds `fuse`'s method.
    #[inline(always)]
    pub(super) fn fuse_holder(&self, fuse: IntactFuse) -> Value {
        match fuse {
            // `ArraySpecies` is proved for the constructor `Array.prototype.constructor` holds
            // (`Vm::array_species_is_array_create`, through `fuse_intact_at`); proved for the
            // prototype, which keeps no `@@species`, it only ever answers `false`.
            IntactFuse::ArrayIterator | IntactFuse::ArrayConstructor | IntactFuse::ArraySpecies => {
                self.proto.array
            }
            IntactFuse::ArrayIteratorNext => self.proto.array_iterator,
            IntactFuse::SetIterator => self.proto.set,
            IntactFuse::SetIteratorNext => self.proto.set_iterator,
            IntactFuse::MapIterator => self.proto.map,
            IntactFuse::MapIteratorNext => self.proto.map_iterator,
            IntactFuse::StringIterator
            | IntactFuse::StringCharCodeAt
            | IntactFuse::StringIncludes => self.proto.string,
            IntactFuse::StringIteratorNext => self.proto.string_iterator,
            IntactFuse::RegExpTest | IntactFuse::RegExpExec => self.proto.regexp,
            // Proved for the realm's RegExp constructor (`Vm::regexp_literal_argument_of`,
            // through `fuse_intact_at`); proved for the prototype it only answers `false`.
            IntactFuse::RegExpSpecies => self.proto.regexp,
            IntactFuse::ObjectToPrimitiveAbsent => self.proto.object,
            IntactFuse::FunctionHasInstance => self.proto.function,
        }
    }

    pub(super) fn iterator_symbol_key(&self) -> Option<PropertyKey> {
        self.well_known_symbols
            .get(WellKnownSymbol::Iterator)
            .map(PropertyKey::symbol)
    }

    /// `fuse`'s key and what its holder keeps under it.
    fn fuse_property(&self, fuse: IntactFuse) -> Option<(PropertyKey, Expect)> {
        let (key, expect) = IntactFuse::SPEC[fuse as usize];
        let key = match key {
            FuseKey::IteratorSymbol => self.iterator_symbol_key()?,
            FuseKey::Next => PropertyKey::string(self.atom.runtime.next),
            FuseKey::Named(name) => PropertyKey::string(self.lookup_atom(name)?),
            FuseKey::Method => {
                let Expect::Native(native) = expect else {
                    return None;
                };
                PropertyKey::string(self.lookup_atom(super::native_rows::row_name(native)?)?)
            }
            FuseKey::SpeciesSymbol => {
                PropertyKey::symbol(self.well_known_symbols.get(WellKnownSymbol::Species)?)
            }
            FuseKey::ToPrimitiveSymbol => {
                PropertyKey::symbol(self.well_known_symbols.get(WellKnownSymbol::ToPrimitive)?)
            }
            FuseKey::HasInstanceSymbol => {
                PropertyKey::symbol(self.well_known_symbols.get(WellKnownSymbol::HasInstance)?)
            }
        };
        Some((key, expect))
    }

    /// Proves `fuse` for `holder` by one lookup, after making the holder a watched prototype
    /// whose writes and layout changes the fuse hears. A holder that cannot be watched answers
    /// without a record.
    #[cold]
    #[inline(never)]
    fn prove_fuse(&mut self, fuse: IntactFuse, holder: Value) -> bool {
        self.heap.mark_prototype(holder);
        let Some(found) = self.fuse_found(fuse, holder) else {
            return false;
        };
        if let Some(subject) = self
            .heap
            .object(holder)
            .and_then(|data| data.watched_subject(&self.heap.extras_arena))
        {
            let breaks = self
                .heap
                .dependencies_mut()
                .fuses_mut()
                .prove(fuse, holder, subject, found);
            if breaks {
                crate::code_dependencies::retire_fuse(fuse);
            }
        }
        found != Found::Other
    }

    /// What `holder` keeps under `fuse`'s key, for a proof to record: the slot of the intrinsic,
    /// the key's absence, or `Other`. `None` where the holder's side descriptors may hold the key
    /// the shape lacks, so no absence can be proved.
    fn fuse_found(&self, fuse: IntactFuse, holder: Value) -> Option<Found> {
        let Some((key, expect)) = self.fuse_property(fuse) else {
            return Some(Found::Other);
        };
        let Some(data) = self.object_data(holder) else {
            return Some(Found::Other);
        };
        let slot = self.property_shape_slot(data.shape(), key);
        match expect {
            Expect::Absent if data.has_side_descriptors(&self.heap.extras_arena) => None,
            Expect::Absent => Some(if slot.is_none() { Found::Absent } else { Found::Other }),
            Expect::Native(native) => Some(match slot {
                Some(slot) if self.holds_intrinsic(fuse, holder, slot, native) => {
                    Found::Slot(SlotIndex::word(slot))
                }
                _ => Found::Other,
            }),
        }
    }

    /// Whether `holder`'s own property at `slot` holds `native` as the current realm's intrinsic:
    /// a data property, or for `FuseKey::SpeciesSymbol` the getter of a getter-only accessor.
    fn holds_intrinsic(&self, fuse: IntactFuse, holder: Value, slot: SlotIndex, native: Native) -> bool {
        let Some(data) = self.object_data(holder) else {
            return false;
        };
        // A getter-only accessor keeps its getter in the slot, as the fuse's intrinsic; a
        // data property holds its value there.
        let getter = matches!(IntactFuse::SPEC[fuse as usize].0, FuseKey::SpeciesSymbol);
        let holds = if getter {
            !self.shape_is_dictionary(data.shape())
                && self
                    .shape_slot_attributes(data.shape(), slot)
                    .is_some_and(ShapeAttributes::slot_getter)
        } else {
            self.slot_attributes(data, slot)
                .is_some_and(|attributes| !attributes.accessor)
        };
        holds
            && self
                .heap
                .property_get(data, slot.index())
                .is_some_and(|value| self.is_current_realm_native(value, native))
    }

    /// Whether ToPrimitive finds no `@@toPrimitive` on `value` without reading any property: an
    /// ordinary object whose prototype is this realm's `Object.prototype`, which keeps none
    /// (`IntactFuse::ObjectToPrimitiveAbsent`), with no own `@@toPrimitive` in its layout and no
    /// side descriptors that could hold one.
    pub(super) fn to_primitive_absent(&mut self, value: Value) -> bool {
        let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::ToPrimitive) else {
            return false;
        };
        if matches!(self.heap.get(value), Some(Cell::Proxy { .. })) {
            return false;
        }
        let Some(object) = self.heap.object(value) else {
            return false;
        };
        let (proto, shape) = (object.proto(), object.shape());
        if proto != self.proto.object
            || object.has_side_descriptors(&self.heap.extras_arena)
            || self
                .property_shape_slot(shape, PropertyKey::symbol(symbol))
                .is_some()
        {
            return false;
        }
        self.fuse_intact(IntactFuse::ObjectToPrimitiveAbsent)
    }

    /// Whether GetIterator on `source` calls the realm's intrinsic `Array.prototype.values`
    /// and each step of the iterator it makes calls the intrinsic
    /// `%ArrayIteratorPrototype%.next`, every Get on the way reading a data property: an
    /// ordinary Array with no own `@@iterator` whose prototype is `Array.prototype`, while
    /// both fuses hold (`IntactFuse::ArrayIterator`, `IntactFuse::ArrayIteratorNext`).
    pub fn array_iteration_intact(&mut self, source: Value) -> bool {
        let Some(array) = self.heap.array(source) else {
            return false;
        };
        if array.is_arguments_object(&self.heap.extras_arena)
            || array.has_side_descriptors(&self.heap.extras_arena)
            || array.proto() != self.proto.array
        {
            return false;
        }
        let shape = array.shape();
        self.shape_iteration_intact(shape)
    }

    /// Whether arrays of layout `shape` iterate by their elements: the shape is the one the
    /// realm's array iterator was proved for, or lacks an own `@@iterator`, and both the array
    /// iterator and its `next` are intact.
    fn shape_iteration_intact(&mut self, shape: ShapeId) -> bool {
        if self.shape.array_iteration != Some(shape) {
            if !self.array_shape_lacks_iterator(shape) {
                return false;
            }
            if !self.shape_is_dictionary(shape) {
                self.shape.array_iteration = Some(shape);
            }
        }
        self.fresh_array_iteration_intact()
    }

    /// Whether spreading an array the VM just made (a rest array: its own present elements on
    /// the realm's `Array.prototype`, no own `@@iterator`) yields its elements without running
    /// guest code: the realm's array iterator and its `next` are intact (`iteration_fuses_intact`).
    #[inline]
    pub fn fresh_array_iteration_intact(&mut self) -> bool {
        self.iteration_fuses_intact(IterationSource::Array, None)
    }

    /// The length of `list` when spreading it yields its stored elements without running
    /// guest code: an array whose iteration is intact (`array_iteration_intact`) holding only
    /// present own data elements, no indexed descriptor, sparse storage or hole. One array
    /// read answers what `array_iteration_intact` and `present_dense_elements` answer apart.
    pub fn intact_spread_length(&mut self, list: Value) -> Option<usize> {
        self.intact_elements_length(list, usize::MAX)
    }

    /// The length of `list` when an array pattern of `count` elements reads its elements
    /// `0..count` with no observable step: `intact_spread_length` requiring only the first
    /// `count` elements present. The pattern's steps never read a later element, so a hole
    /// past them does not fail the check, and the check costs O(count), not O(length).
    pub fn intact_pattern_length(&mut self, list: Value, count: usize) -> Option<usize> {
        self.intact_elements_length(list, count)
    }

    /// `intact_spread_length`, looking for holes among the first `scanned` elements only.
    fn intact_elements_length(&mut self, list: Value, scanned: usize) -> Option<usize> {
        let array = self.heap.array(list)?;
        if array.is_inline_elements()
            || array.is_arguments_object(&self.heap.extras_arena)
            || array.has_side_descriptors(&self.heap.extras_arena)
            || array.has_indexed_descriptors(&self.heap.extras_arena)
            || array.proto() != self.proto.array
        {
            return None;
        }
        let shape = array.shape();
        // Only an array that ever held sparse elements may have them (`mark_sparse_elements`,
        // which each sparse write makes and nothing clears): any other skips the table's probe.
        let ever_sparse = array.has_sparse_elements(&self.heap.extras_arena);
        let elements = array.elements(&self.heap.extras_arena);
        let length = elements.len(&self.heap.element_arena);
        // A narrow backing holds no hole; a wide one is scanned in place (`as_slice` would copy
        // a narrow one out).
        if elements.wide_values(&self.heap.element_arena).is_some_and(|values| {
            values[..scanned.min(length)]
                .iter()
                .any(|value| value.is_deleted())
        }) || (ever_sparse && self.heap.sparse_length(list).is_some())
        {
            return None;
        }
        self.shape_iteration_intact(shape).then_some(length)
    }

    /// Whether array shape `shape` has no own `@@iterator`, remembered for a shape that keeps
    /// its properties (no dictionary) until shape compaction renumbers the shapes.
    #[cold]
    #[inline(never)]
    fn array_shape_lacks_iterator(&mut self, shape: ShapeId) -> bool {
        let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::Iterator) else {
            return false;
        };
        self.property_shape_slot(shape, PropertyKey::symbol(symbol))
            .is_none()
    }

    /// Whether each of `builtins` is this realm's own method, an own data property of the
    /// realm's prototype that holds it (its fuse): a host step computing what guest code
    /// calling them would compute then calls nothing a script could observe.
    pub(crate) fn embedding_builtins_intact(&mut self, builtins: &[crate::IntactBuiltin]) -> bool {
        builtins.iter().all(|builtin| {
            self.fuse_intact(match builtin {
                crate::IntactBuiltin::StringCharCodeAt => IntactFuse::StringCharCodeAt,
                crate::IntactBuiltin::StringIncludes => IntactFuse::StringIncludes,
                crate::IntactBuiltin::RegExpTest => IntactFuse::RegExpTest,
                crate::IntactBuiltin::RegExpExec => IntactFuse::RegExpExec,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::test_host::TestHost;
    use crate::{Engine, Runtime};

    #[test]
    fn iteration_proofs_cover_both_methods_of_each_source() {
        use super::{FuseKey, IntactFuse, IterationSource};
        use crate::code_dependencies::{Found, Fuses};

        let mut seen = [false; IterationSource::COUNT];
        for kind in [IterationSource::Array, IterationSource::Map, IterationSource::Set, IterationSource::String] {
            assert!(!std::mem::replace(&mut seen[kind as usize], true));
            let [iterator, next] = kind.fuses();
            assert_eq!(IntactFuse::SPEC[iterator as usize].0, FuseKey::IteratorSymbol);
            assert_eq!(IntactFuse::SPEC[next as usize].0, FuseKey::Next);
            for (changed, other) in [(iterator, next), (next, iterator)] {
                let mut facts = Fuses::default();
                let holder = crate::Value::TRUE;
                facts.prove(changed, holder, 4, Found::Slot(1));
                facts.prove(other, holder, 4, Found::Slot(2));
                assert_ne!(facts.note_slot_write(4, 1), 0);
                assert_eq!(facts.intact(changed, holder), Some(false));
                assert_eq!(facts.intact(other, holder), Some(true));
            }
        }
        assert!(seen.into_iter().all(|visited| visited));
    }

    fn printed(source: &str) -> Vec<String> {
        crate::test_host::on_worker_stack(|| {
            let host = TestHost::default();
            let program = Engine::specialize(source, "fuses.js").unwrap();
            Runtime::new(host.clone()).execute(&program).unwrap();
            host.lines().clone()
        })
    }

    #[test]
    fn array_iteration_fuses_pop_on_their_slot_writes_and_survive_unrelated_layout_changes() {
        let source = r#"
const out = [];
const spread = (xs) => [...xs].join("");
const forOf = (xs) => { let s = ""; for (const x of xs) s += x; return s; };
for (let i = 0; i < 200; i++) { spread([1, 2]); forOf([1, 2]); }
Array.prototype.extra = function () {}; Object.defineProperty(Array.prototype, "other", { value: 1, configurable: true });
out.push(spread([1, 2]), forOf([3, 4]));
const proto = Object.getPrototypeOf([][Symbol.iterator]()); const next = proto.next;
let steps = 0; proto.next = function () { steps++; return next.call(this); };
out.push(spread([5, 6]), forOf([7]), steps); proto.next = next;
const values = Array.prototype[Symbol.iterator];
Array.prototype[Symbol.iterator] = function* () { yield "own"; };
const [first] = [8, 9]; out.push(spread([1, 2]), forOf([3]), first, Math.max(...[1, 2]));
Array.prototype[Symbol.iterator] = values; out.push(spread([1, 2]), forOf([3, 4]));
delete Array.prototype[Symbol.iterator];
try { spread([1]); out.push("no error"); } catch (e) { out.push(e.constructor.name); }
Array.prototype[Symbol.iterator] = values; out.push(spread([4, 5]));
print(out.join(" "));
"#;
        assert_eq!(
            printed(source),
            ["12 34 56 7 5 own own own NaN 12 34 TypeError 45"]
        );
    }

    #[test]
    fn dense_view_searches_and_join_read_what_the_generic_algorithms_read() {
        let source = r#"
const out = [];
const a = [1, "a", NaN, undefined, null, -0, 10n, , "b"];
for (const s of [1, "a", NaN, undefined, 0, 10n, "b", "z"]) out.push([a.includes(s), a.indexOf(s), a.lastIndexOf(s), a.includes(s, 6)].join());
Array.prototype[7] = "p";
out.push(a.includes("p"), a.indexOf("p"), a.lastIndexOf("p"));
delete Array.prototype[7];
const shrink = [1, 2, 3, 4];
out.push(shrink.indexOf(4, { valueOf() { shrink.length = 2; return 0; } }));
const getter = [1, 2, 3]; Object.defineProperty(getter, 1, { get() { getter.length = 1; return 2; } });
out.push(getter.includes(3), getter.indexOf(3));
out.push([1, "a", null, undefined, true, -0, 1.5, , "é"].join("-"));
const log = []; const o = { toString() { log.push("o"); return "O"; } };
out.push([1, o, 3].join(","), log.join());
print(out.join(" | "));
"#;
        assert_eq!(
            printed(source),
            [
                r#"true,0,0,false | true,1,1,false | true,-1,-1,false | true,3,3,true | true,5,5,false | true,6,6,true | true,8,8,true | false,-1,-1,false | true | 7 | 7 | -1 | false | -1 | 1-a---true-0-1.5--é | 1,O,3 | o"#
            ]
        );
    }

    #[test]
    fn intact_collection_sources_copy_and_iterate_as_the_protocol_does() {
        let source = r#"
const out = [];
const m = new Map([[1, "a"], [NaN, "n"], [-0, "z"]]);
const copy = new Map(m); copy.set("new", 1);
out.push([...copy].join(";"), m.size, copy.size, Object.is([...copy.keys()][2], -0));
const holes = new Set(); for (let i = 0; i < 30; i++) holes.add(i); for (let i = 0; i < 30; i += 3) holes.delete(i);
const hc = new Set(holes); hc.add(0); out.push([...hc].join(), hc.size, holes.size);
out.push([...new Set("hello")].join(""), Array.from("a\u{1F600}b").length, [...new Map([[1, 2]])].join());
const calls = []; const set = Map.prototype.set;
Map.prototype.set = function (k, v) { calls.push(k); return set.call(this, k, v); };
out.push(new Map(new Map([[1, 2], [3, 4]])).size, calls.join()); Map.prototype.set = set;
const next = Object.getPrototypeOf(new Set()[Symbol.iterator]()).next; let steps = 0;
Object.getPrototypeOf(new Set()[Symbol.iterator]()).next = function () { steps++; return next.call(this); };
out.push(new Set(new Set([1, 2])).size, [...new Set([1])].length, steps);
Object.getPrototypeOf(new Set()[Symbol.iterator]()).next = next;
const iterator = String.prototype[Symbol.iterator];
String.prototype[Symbol.iterator] = function* () { yield "X"; };
out.push([...new Set("ab")].join(""), Array.from("ab").join(""));
String.prototype[Symbol.iterator] = iterator;
const own = new Set([1, 2]); own[Symbol.iterator] = function* () { yield "own"; };
out.push([...own].join(), [...new Set(own)].join());
const seen = []; const growing = new Set([1]); for (const v of growing) { seen.push(v); if (v < 4) growing.add(v + 1); }
out.push(seen.join(""));
const mm = new Map([[1, 1], [2, 2], [3, 3]]); const e = []; for (const [k] of mm) { e.push(k); if (k === 1) mm.delete(2); }
out.push(e.join(""));
print(out.join(" | "));
"#;
        assert_eq!(
            printed(source),
            [
                r#"1,a;NaN,n;0,z;new,1 | 3 | 4 | false | 1,2,4,5,7,8,10,11,13,14,16,17,19,20,22,23,25,26,28,29,0 | 21 | 20 | helo | 3 | 1,2 | 2 | 1,3,1,3 | 2 | 1 | 5 | X | X | own | own | 1234 | 13"#
            ]
        );
    }
}
