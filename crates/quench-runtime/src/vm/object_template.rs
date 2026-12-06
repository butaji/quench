//! Object templates: the graph one construction built, copied in place of running the
//! construction again (`Vm::instantiate_object_template`).
//!
//! A host captures a template from two constructions of the same call (`capture`). Each
//! slot both hold the same value of is shared by every copy; each slot holding a different
//! object of each is an object the construction makes anew, copied in turn. A copy has the
//! template's shapes, prototypes and values, so its keys, their order and attributes are a
//! construction's by identity of layout.
//!
//! A copy equals a new construction only while what the construction read still holds:
//! - the layout of each object on the prototype chains of the graph's objects and of the
//!   probes' holders: its shape (keys, attributes, accessors) and its prototype, which every
//!   key the construction looked up or assigned through the chain depends on;
//! - each probe, an own data property of a holder the host names, value for value.
//!
//! Any other read must be immutable for the host's construction, which the host states by
//! its choice of probes.
//!
//! A template's parameters are own data properties of its root that each copy takes from
//! its caller instead (`instantiate_object_template`'s arguments): the values a host's
//! construction assigns per instance, which the two constructions need not share. The template roots every object it guards, so none is freed and
//! its record reused, and remaps their shapes when shapes are compacted
//! (`remap_object_template_shapes`).
use super::Vm;
use super::property_key::PropertyKey;
use crate::heap::RootId;
use crate::value::Value;
use smallvec::SmallVec;

/// The handle a capture returns: the template's index in `Vm::object_templates`.
#[quench_macros::test_visible]
pub(crate) type ObjectTemplateId = u32;

/// The graph objects a copy makes without a heap allocation of its own bookkeeping.
const INLINE_COPIES: usize = 8;
/// The slots of one object a copy assembles without a heap allocation.
const INLINE_SLOTS: usize = 64;

/// One object of a template's graph.
struct TemplateNode {
    /// The captured object, which no guest code reaches, so its shape stays the
    /// construction's.
    source: Value,
    prototype: Value,
    /// The captured object's values, a slot holding an object each copy makes anew
    /// standing for it until a copy writes the copy's.
    values: Box<[Value]>,
    /// Slots holding objects each copy makes anew, and the node (earlier in the graph's
    /// order) each copies.
    fresh: Box<[(u32, u32)]>,
    /// Whether the object is an empty array: a copy is a new empty array of its prototype.
    array: bool,
}

/// An object whose layout a template's construction read, as it was at capture.
struct TemplateLayout {
    object: Value,
    shape: u32,
    prototype: Value,
}

/// An own data property a construction reads, at the slot its holder's guarded shape
/// (`TemplateLayout`) keeps it in, and its value at capture; `None` slot for an absent key.
struct TemplateProbe {
    holder: Value,
    slot: Option<u32>,
    value: Value,
}

pub(crate) struct ObjectTemplate {
    /// Children before parents; the root last.
    nodes: Box<[TemplateNode]>,
    layouts: Box<[TemplateLayout]>,
    probes: Box<[TemplateProbe]>,
    /// The root's slots each copy takes from its arguments, in the order the capture named
    /// their keys.
    parameters: Box<[u32]>,
    /// The cell of the guarded objects (`Dependencies::subjects_cell`) under which the layouts
    /// last held, when every guarded object is a watched prototype, whose layout changes
    /// retire it: while it holds, so do they, whatever other prototypes do. `None` when one
    /// could not be marked, so each copy checks them.
    layouts_proved: Option<std::cell::Cell<crate::heap::ChainCell>>,
    /// Keeps the graph and every guarded object and probed value alive, so each compares
    /// by identity for the template's lifetime.
    _roots: Box<[RootId]>,
}

impl Vm {
    /// A template of `template`'s graph, found against `witness`, which a second
    /// construction of the same call built, with `probes` (holder, key) read now. `None`
    /// when the two differ other than by objects each made anew, a node is not a plain
    /// extensible record or an empty array, or a guarded layout or probe is not one a
    /// shape alone describes. `parameters` names own data properties of `template` that
    /// each copy takes from its arguments; the two constructions may hold anything there.
    #[quench_macros::test_visible]
    pub(crate) fn capture_object_template(
        &mut self,
        template: Value,
        witness: Value,
        probes: &[(Value, Value)],
        parameters: &[Value],
    ) -> Option<ObjectTemplateId> {
        let slots = self.template_parameter_slots(template, parameters)?;
        let mut nodes = Vec::new();
        let mut seen = Vec::new();
        self.template_node(template, witness, &slots, &mut nodes, &mut seen)?;
        let (layouts, captured) = self.guard_template_graph(&nodes, probes)?;
        let layouts_proved = self
            .template_layouts_cell(&layouts)
            .map(std::cell::Cell::new);
        let roots = self.root_template_objects(template, &layouts, &captured);
        let id = ObjectTemplateId::try_from(self.shape_state.object_templates.len()).ok()?;
        self.shape_state.object_templates.push(ObjectTemplate {
            nodes: nodes.into_boxed_slice(),
            layouts: layouts.into_boxed_slice(),
            probes: captured.into_boxed_slice(),
            parameters: slots.into_boxed_slice(),
            layouts_proved,
            _roots: roots,
        });
        Some(id)
    }

    /// The layouts the graph's chains and the probes' holders guard, with the probes' captured
    /// reads; each guarded prototype is marked, so a layout change retires the template's cell.
    fn guard_template_graph(
        &mut self,
        nodes: &[TemplateNode],
        probes: &[(Value, Value)],
    ) -> Option<(Vec<TemplateLayout>, Vec<TemplateProbe>)> {
        let mut layouts: Vec<TemplateLayout> = Vec::new();
        for node in nodes {
            self.guard_template_chain(node.prototype, &mut layouts)?;
        }
        let captured = self.capture_template_probes(probes, &mut layouts)?;
        // Watched prototypes retire their cells on any change to their layout.
        for layout in &layouts {
            self.core.heap.mark_prototype(layout.object);
        }
        Some((layouts, captured))
    }

    /// The slot of each own data property of `template` that `parameters` names, in order.
    /// `None` when one is absent, an accessor, or out of range.
    fn template_parameter_slots(
        &mut self,
        template: Value,
        parameters: &[Value],
    ) -> Option<Vec<u32>> {
        let mut slots = Vec::with_capacity(parameters.len());
        for &key in parameters {
            let key = self.template_probe_key(key)?;
            let data = self.core.heap.object(template)?;
            let shape = data.shape();
            let slot = self.property_shape_slot(shape, key)?;
            if self.shape_may_have_accessors(shape) && self.slot_attributes(data, slot)?.accessor {
                return None;
            }
            slots.push(u32::try_from(slot).ok()?);
        }
        Some(slots)
    }

    /// Guards each probe's holder and its prototype chain in `layouts`, and reads each probe's
    /// captured slot and value.
    fn capture_template_probes(
        &mut self,
        probes: &[(Value, Value)],
        layouts: &mut Vec<TemplateLayout>,
    ) -> Option<Vec<TemplateProbe>> {
        let mut captured = Vec::with_capacity(probes.len());
        for &(holder, key) in probes {
            let key = self.template_probe_key(key)?;
            self.guard_template_layout(holder, layouts)?;
            let prototype = self.template_layout_object(holder)?.proto();
            self.guard_template_chain(prototype, layouts)?;
            let data = self.template_layout_object(holder)?;
            let shape = data.shape();
            let slot = self.property_shape_slot(shape, key);
            let value = match slot {
                Some(slot) => {
                    if self.shape_may_have_accessors(shape)
                        && self.slot_attributes(data, slot)?.accessor
                    {
                        return None;
                    }
                    self.core.heap.property_get(data, slot)?
                }
                None => Value::DELETED,
            };
            captured.push(TemplateProbe {
                holder,
                slot: slot.map(u32::try_from).transpose().ok()?,
                value,
            });
        }
        Some(captured)
    }

    /// Roots the template, each guarded object and each probed value, so each compares by
    /// identity for the template's lifetime.
    fn root_template_objects(
        &mut self,
        template: Value,
        layouts: &[TemplateLayout],
        captured: &[TemplateProbe],
    ) -> Box<[RootId]> {
        let mut kept = vec![template];
        kept.extend(layouts.iter().map(|layout| layout.object));
        kept.extend(captured.iter().map(|probe| probe.value));
        kept.into_iter().map(|value| self.root(value)).collect()
    }

    /// A copy of template `id`'s graph with `arguments` in its parameters, or `None` when a
    /// read of its construction no longer holds or the arguments are not one per parameter;
    /// the caller then constructs.
    #[quench_macros::test_visible]
    pub(crate) fn instantiate_object_template(
        &mut self,
        id: ObjectTemplateId,
        arguments: &[Value],
    ) -> Option<Value> {
        let template = self.shape_state.object_templates.get(id as usize)?;
        if template.parameters.len() != arguments.len() || !self.template_reads_hold(template) {
            return None;
        }
        let root = template.nodes.len().checked_sub(1)?;
        let mut copies: SmallVec<[Value; INLINE_COPIES]> = SmallVec::new();
        let mut values: SmallVec<[Value; INLINE_SLOTS]> = SmallVec::new();
        for index in 0..self.shape_state.object_templates[id as usize].nodes.len() {
            let copy = self.copy_template_node(id, index, root, arguments, &copies, &mut values)?;
            copies.push(copy);
        }
        copies.last().copied()
    }

    /// The copy of node `index` of template `id`, its values assembled in the scratch `values`.
    fn copy_template_node(
        &mut self,
        id: ObjectTemplateId,
        index: usize,
        root: usize,
        arguments: &[Value],
        copies: &[Value],
        values: &mut SmallVec<[Value; INLINE_SLOTS]>,
    ) -> Option<Value> {
        let node = &self.shape_state.object_templates[id as usize].nodes[index];
        if node.array {
            let prototype = node.prototype;
            return Some(self.new_array_with_prototype(Vec::new(), prototype));
        }
        // A captured object's shape is its own: its id is renumbered with the others.
        let (prototype, shape) = (node.prototype, self.core.heap.object(node.source)?.shape());
        values.clear();
        values.extend_from_slice(&node.values);
        for &(slot, child) in &node.fresh {
            values[slot as usize] = copies[child as usize];
        }
        if index == root {
            for (&slot, &argument) in self.shape_state.object_templates[id as usize]
                .parameters
                .iter()
                .zip(arguments)
            {
                values[slot as usize] = argument;
            }
        }
        let copy = self
            .heap
            .alloc_object_with_properties(prototype, shape, values);
        Some(copy)
    }

    /// Renumbers the shapes templates guard as shape compaction renumbers every live one.
    pub(super) fn remap_object_template_shapes(&mut self, mapping: &[u32]) {
        for layout in self
            .object_templates
            .iter_mut()
            .flat_map(|template| template.layouts.iter_mut())
        {
            layout.shape = mapping[layout.shape as usize];
        }
    }

    /// The cell of the guarded objects' layouts, where each is a watched prototype; `None`
    /// where one is not, so each copy checks them.
    fn template_layouts_cell(&self, layouts: &[TemplateLayout]) -> Option<crate::heap::ChainCell> {
        let subjects = layouts
            .iter()
            .map(|layout| {
                self.template_layout_object(layout.object)
                    .filter(|object| object.was_used_as_prototype())
                    .and_then(crate::heap::Object::watched_subject)
            })
            .collect::<Option<SmallVec<[u32; INLINE_COPIES]>>>()?;
        Some(self.core.heap.dependencies().subjects_cell(&subjects))
    }

    fn template_reads_hold(&self, template: &ObjectTemplate) -> bool {
        let proved = template
            .layouts_proved
            .as_ref()
            .is_some_and(|proved| proved.get().holds());
        let layouts = proved
            || template.layouts.iter().all(|layout| {
                self.template_layout_object(layout.object)
                    .is_some_and(|object| {
                        object.shape() == layout.shape && object.proto() == layout.prototype
                    })
            });
        // Layouts found again as captured hold under a new cell until the next change.
        if layouts
            && !proved
            && let Some(slot) = &template.layouts_proved
            && let Some(cell) = self.template_layouts_cell(&template.layouts)
        {
            slot.set(cell);
        }
        layouts
            && template.probes.iter().all(|probe| {
                let Some(slot) = probe.slot else {
                    return true;
                };
                self.template_layout_object(probe.holder)
                    .and_then(|object| self.core.heap.property_get(object, slot as usize))
                    == Some(probe.value)
            })
    }

    /// Adds the node of `template` (and of each object it holds anew) to `nodes`, children
    /// first; its index. `seen` maps the graph's objects to their nodes, so an object the
    /// graph holds twice is copied once. `parameters` are slots of this node that copies take
    /// from their arguments, compared to nothing.
    fn template_node(
        &self,
        template: Value,
        witness: Value,
        parameters: &[u32],
        nodes: &mut Vec<TemplateNode>,
        seen: &mut Vec<(Value, Value, u32)>,
    ) -> Option<u32> {
        if let Some(&(_, paired, index)) = seen.iter().find(|(source, ..)| *source == template) {
            return (paired == witness).then_some(index);
        }
        let (object, other) = (
            self.core.heap.object(template)?,
            self.core.heap.object(witness)?,
        );
        if !self.template_pair_is_plain(template, witness, object, other) {
            return None;
        }
        let array = object.is_array();
        let len = self.shape_state.shapes[object.exact_shape() as usize].storage_len();
        if array && !self.template_arrays_empty(template, witness, len) {
            return None;
        }
        let (values, fresh) =
            self.template_node_slots(template, witness, parameters, len, nodes, seen)?;
        let index = u32::try_from(nodes.len()).ok()?;
        nodes.push(TemplateNode {
            source: template,
            prototype: object.proto(),
            values: values.into_boxed_slice(),
            fresh: fresh.into_boxed_slice(),
            array,
        });
        seen.push((template, witness, index));
        Some(index)
    }

    /// Whether `template` and `witness` (`object` and `other`) share a shape and a prototype,
    /// are not dictionaries, and are both records a template copies.
    fn template_pair_is_plain(
        &self,
        template: Value,
        witness: Value,
        object: &crate::heap::Object,
        other: &crate::heap::Object,
    ) -> bool {
        let shape = object.exact_shape();
        shape == other.exact_shape()
            && object.proto() == other.proto()
            && !self.shape_is_dictionary(shape)
            && self.template_record(template)
            && self.template_record(witness)
    }

    /// Whether an array node is empty in both `template` and `witness`, which has `len` slots.
    fn template_arrays_empty(&self, template: Value, witness: Value, len: usize) -> bool {
        len == 0 && self.empty_array(template) && self.empty_array(witness)
    }

    /// The slot values of a node's `len` slots (`template`'s, each of which copies take as
    /// is), and the slots holding objects each copy makes anew, recorded as
    /// (slot, node of the object). Slots in `parameters` are compared to nothing.
    fn template_node_slots(
        &self,
        template: Value,
        witness: Value,
        parameters: &[u32],
        len: usize,
        nodes: &mut Vec<TemplateNode>,
        seen: &mut Vec<(Value, Value, u32)>,
    ) -> Option<(Vec<Value>, Vec<(u32, u32)>)> {
        let (object, other) = (
            self.core.heap.object(template)?,
            self.core.heap.object(witness)?,
        );
        let mut values = Vec::with_capacity(len);
        let mut fresh = Vec::new();
        for slot in 0..len {
            let (value, paired) = (
                self.core.heap.property_get(object, slot)?,
                self.core.heap.property_get(other, slot)?,
            );
            let parameter = parameters
                .iter()
                .any(|&parameter| parameter as usize == slot);
            if value != paired && !parameter {
                fresh.push((
                    u32::try_from(slot).ok()?,
                    self.template_node(value, paired, &[], nodes, seen)?,
                ));
            }
            values.push(value);
        }
        Some((values, fresh))
    }

    /// Guards `object` and each object on its prototype chain (`TemplateLayout`).
    fn guard_template_chain(
        &self,
        mut object: Value,
        layouts: &mut Vec<TemplateLayout>,
    ) -> Option<()> {
        while !object.is_null() {
            self.guard_template_layout(object, layouts)?;
            object = self.template_layout_object(object)?.proto();
        }
        Some(())
    }

    fn guard_template_layout(
        &self,
        object: Value,
        layouts: &mut Vec<TemplateLayout>,
    ) -> Option<()> {
        if layouts.iter().any(|layout| layout.object == object) {
            return Some(());
        }
        let data = self.template_layout_object(object)?;
        // A dictionary keeps its shape across changes, and side descriptors and exotic
        // objects keep properties no shape describes.
        if self.shape_is_dictionary(data.exact_shape())
            || data.has_side_descriptors()
            || data.is_module_namespace()
        {
            return None;
        }
        layouts.push(TemplateLayout {
            object,
            shape: data.shape(),
            prototype: data.proto(),
        });
        Some(())
    }

    /// The ordinary object part of `value`: a function's own, else the object's.
    fn template_layout_object(&self, value: Value) -> Option<&crate::heap::Object> {
        match self.core.heap.function(value) {
            Some(function) => Some(&function.object),
            None => self.core.heap.object(value),
        }
    }

    /// Whether `value` is an object a template copies as its record: an extensible plain
    /// object or array, never a prototype, whose shape describes every own property.
    fn template_record(&self, value: Value) -> bool {
        let is_record =
            value.direct_object_index().is_some() || value.direct_array_index().is_some();
        is_record
            && self.core.heap.object(value).is_some_and(|object| {
                object.is_extensible()
                    && !object.was_used_as_prototype()
                    && !object.has_side_descriptors()
                    && !object.is_module_namespace()
            })
    }

    fn empty_array(&self, value: Value) -> bool {
        self.core
            .heap
            .array_elements(value)
            .is_some_and(|elements| elements.is_empty())
            && self
                .heap
                .sparse_length(value)
                .is_none_or(|length| length == 0)
    }

    fn template_probe_key(&mut self, key: Value) -> Option<PropertyKey> {
        if let Some(atom) = self.string_key_atom(key) {
            return Some(PropertyKey::string(atom));
        }
        self.core
            .heap
            .is_symbol(key)
            .then_some(PropertyKey::symbol(key))
    }
}
