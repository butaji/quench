//! The state of one JSON.stringify: its options, the containers being written, and the member
//! plans kept between calls.

use super::*;

/// The containers being written, inline up to this nesting.
pub(super) const JSON_PLAIN_INLINE_ANCESTORS: usize = 16;

/// The bytes of a member's key text (`JsonMember::key`) before its quoted key: the comma.
pub(super) const JSON_KEY_TEXT_COMMA: usize = 1;

/// JSON.stringify's arguments past the value, as its steps read them: the replacer function,
/// the property list of a replacer array, and the gap. The steady call passes none.
#[derive(Default)]
pub(super) struct JsonOptions {
    pub(super) replacer: Option<Value>,
    pub(super) property_list: Option<Vec<Atom>>,
    pub(super) gap: String,
}

/// Why the writer stopped: the steady call met a value that needs the specification's steps,
/// having observed nothing (`Plain`), or a step threw.
pub(super) enum JsonStop {
    Plain,
    Thrown(JsError),
}

impl From<JsError> for JsonStop {
    fn from(error: JsError) -> Self {
        Self::Thrown(error)
    }
}

/// What SerializeJSONProperty did with a value: wrote it, or omitted it (`false`).
pub(super) type JsonStep = Result<bool, JsonStop>;

/// The state of one stringification. What a shape and prototype decide (lacking `toJSON`, an
/// object's members) holds while the collection epoch it was decided under holds and the chain
/// cell of its prototypes holds (`JsonPlanProof`); the specification's steps report each place
/// guest code may have run (`JsonWriter::after_guest_code`).
pub(super) struct JsonWriter {
    pub(super) to_json: Atom,
    /// The root value's key in its wrapper object.
    pub(super) empty: Atom,
    pub(super) options: JsonOptions,
    /// The containers being written: the cycle test, and the gap's indentation depth.
    pub(super) ancestors: smallvec::SmallVec<[Value; JSON_PLAIN_INLINE_ANCESTORS]>,
    pub(super) output: JsonText,
    /// The collection epoch the plans were proved under.
    pub(super) epoch: u64,
    /// Counts the places guest code may have run: a plan or a dense array proved under one
    /// count describes its object while the count holds.
    pub(super) steps: u64,
    /// That the array (shape, prototype) lacks `toJSON`, and the chain cell of its prototype
    /// it was proved over.
    pub(super) array_lacks_to_json: Option<((u32, Value), crate::heap::ChainCell)>,
    /// The member plan of each ordinary object's shape, indexed by the shape id (a dense index
    /// into the shape table), with the prototype the plan was proved for: an object of the
    /// shape under another prototype is planned afresh, and replaces the entry.
    pub(super) plans: Vec<Option<(Value, JsonPlanProof)>>,
    /// The `,"key":` text of every planned member: an object's keys recur across the objects
    /// of a payload, so each shape's are quoted once. Only a new run clears it, so the plans a
    /// run is writing keep their text when the proofs are dropped.
    pub(super) key_text: JsonText,
}

/// One enumerable data member of a planned object: its key, its slot, and its `,"key":`
/// text's range in `JsonWriter::key_text`, whose first byte, the comma, a first written
/// member skips.
#[derive(Clone, Copy)]
pub(super) struct JsonMember {
    pub(super) atom: Atom,
    pub(super) slot: u32,
    pub(super) key: (u32, u32),
}

/// The members of an object being written, fixed as it is entered (SerializeJSONObject's K):
/// its plan's, whose slots hold their values while `steps` holds, or keys whose values are
/// read by key.
pub(super) enum JsonMembers {
    Planned {
        plan: std::rc::Rc<[JsonMember]>,
        steps: u64,
    },
    Keys(super::object_keys::EnumerableKeys<Atom>),
}

impl JsonMembers {
    #[inline]
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Planned { plan, .. } => plan.len(),
            Self::Keys(keys) => keys.len(),
        }
    }
}

/// What stringifications keep between calls (`Vm::json_plain`): the writer, with its text
/// buffer and the member plans of the (shape, prototype) pairs met, as V8 keeps a map's "fast
/// serializable" bit. A plan is a fact of a shape and a prototype chain, so it holds while the
/// collection epoch (shape ids, prototype records) stays where it was when it was made, and the
/// chain cell of its prototypes (`JsonPlanProof`) holds: a prototype gaining `toJSON` or an
/// accessor retires that cell alone.
#[derive(Default)]
pub(crate) struct JsonPlainCache {
    /// Boxed so a call moves the state out and back as one pointer; a nested call (from a
    /// `toJSON` or replacer) finds none and makes its own.
    pub(super) write: Option<Box<JsonWriter>>,
}

/// A member plan (or its refusal, `None`) proved for one (shape, prototype) pair, held while
/// the chain cell of the prototype it read holds (`JsonWriter::plans`).
#[derive(Clone)]
pub(super) struct JsonPlanProof {
    pub(super) cell: crate::heap::ChainCell,
    pub(super) plan: Option<std::rc::Rc<[JsonMember]>>,
}

impl JsonWriter {
    pub(super) fn new(to_json: Atom, empty: Atom, epoch: u64) -> Self {
        Self {
            to_json,
            empty,
            options: JsonOptions::default(),
            ancestors: Default::default(),
            output: JsonText::new(),
            epoch,
            steps: 0,
            array_lacks_to_json: None,
            plans: Default::default(),
            key_text: JsonText::new(),
        }
    }

    /// Forgets every proof, keeping the plans being written their key text.
    #[inline]
    pub(super) fn forget_proofs(&mut self) {
        self.array_lacks_to_json = None;
        self.plans.clear();
    }

    /// Forgets every plan and its key text, between runs.
    #[inline]
    pub(super) fn forget_plans(&mut self) {
        self.forget_proofs();
        self.key_text.clear();
    }

    /// Starts a run under `epoch`: plans proved under another collection epoch are forgotten.
    #[inline]
    pub(super) fn prove(&mut self, epoch: u64) {
        if self.epoch != epoch {
            self.forget_plans();
            self.epoch = epoch;
        }
    }

    /// Records that guest code may have run, leaving `epoch`: no planned slot or dense element
    /// proved before is read again, and plans proved under another collection epoch are dropped.
    #[inline]
    pub(super) fn after_guest_code(&mut self, epoch: u64) {
        self.steps += 1;
        if self.epoch != epoch {
            self.forget_proofs();
            self.epoch = epoch;
        }
    }

    /// Starts a member of the innermost container, which already holds `written` members:
    /// the separator, then the line break and indentation a gap asks for.
    #[inline]
    pub(super) fn begin_member(&mut self, written: usize) {
        if written != 0 {
            self.output.push(b',');
        }
        if !self.options.gap.is_empty() {
            self.output.push(b'\n');
            write_indent(&mut self.output, &self.options.gap, self.ancestors.len());
        }
    }

    /// `begin_member` and the planned member's quoted key and colon, from its key text.
    pub(super) fn begin_planned_member(&mut self, member: JsonMember, written: usize) {
        let (start, end) = (member.key.0 as usize, member.key.1 as usize);
        if self.options.gap.is_empty() {
            let start = start + if written == 0 { JSON_KEY_TEXT_COMMA } else { 0 };
            self.output.extend_from_slice(&self.key_text[start..end]);
        } else {
            self.begin_member(written);
            self.output
                .extend_from_slice(&self.key_text[start + JSON_KEY_TEXT_COMMA..end]);
            self.output.push(b' ');
        }
    }

    /// The text between a member's key and its value.
    #[inline]
    pub(super) fn write_colon(&mut self) {
        self.output
            .extend_from_slice(if self.options.gap.is_empty() {
                b":"
            } else {
                b": "
            });
    }

    /// Closes the innermost container of `written` members with `close`.
    pub(super) fn end_container(&mut self, written: usize, close: u8) {
        if written != 0 && !self.options.gap.is_empty() {
            self.output.push(b'\n');
            write_indent(
                &mut self.output,
                &self.options.gap,
                self.ancestors.len() - 1,
            );
        }
        self.output.push(close);
    }
}

/// `JSON.stringify(value, replacer, space)`'s argument positions.
pub(super) const JSON_REPLACER_ARGUMENT: usize = 1;
pub(super) const JSON_SPACE_ARGUMENT: usize = 2;

/// SerializeJSONValue's TypeError for a BigInt.
pub(super) const JSON_BIGINT_MESSAGE: &str = "Do not know how to serialize a BigInt";

/// The key SerializeJSONProperty reads from its holder: an array index, or a property name.
/// Its string value is allocated only for the `toJSON` and replacer calls that receive it.
#[derive(Clone, Copy)]
pub(super) enum JsonKey {
    Index(usize),
    Name(Atom),
}
