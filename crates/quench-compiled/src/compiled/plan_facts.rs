//! Plan and facts records of the compiled tiers: construct plans, the length reads, and the admission of an
//! instruction's row family by the plans its tier proves for it (`admitted`).

use super::*;
use quench_runtime::bytecode::Decoder;

/// The questions a tier's plans answer about one instruction, which decide whether they admit its row family
/// (`admitted`): each names a plan the row needs, so a tier that proves none answers `false` for it.
pub(crate) trait PlanFacts {
    /// The row reads the closed function's `this`.
    fn this(&self) -> bool;
    /// The row reads or writes an environment slot.
    fn slot(&self) -> bool;
    /// The row has a host value the caller computed at the edge.
    fn host(&self) -> bool;
    /// The row converts or concatenates a text.
    fn text(&self) -> bool;
    /// The operands' facts decide a generic step's domain.
    fn generic(&self) -> bool;
    /// The row allocates a record the caller placed.
    fn allocated(&self) -> bool;
    /// The literal's row defines an element of its array.
    fn element_write(&self) -> bool;
    /// The row reads an element of a typed view in an activation-local slot.
    fn local_element(&self) -> bool;
    /// The row reads an element of its array.
    fn element_read(&self) -> bool;
    /// The row stores an element of its array.
    fn element_store(&self) -> bool;
    /// The indexed access's key is a proved name.
    fn named(&self) -> bool;
    /// The row's environment steps are the caller's frame slots.
    fn environment(&self) -> bool;
    /// The row stores a field.
    fn store(&self) -> bool;
    /// The running loop closes its iterator on its own path.
    fn cleanup(&self) -> bool;
    /// The row reads a field.
    fn field(&self) -> bool;
    /// The row makes a call the caller realizes.
    fn call(&self) -> bool;
    /// The row reads a name no binding holds, which raises.
    fn unbound(&self) -> bool;
    /// The row is a branch table.
    fn table(&self) -> bool;
}

/// Whether the plans admit an instruction of row family `decoder` (`None`: no staged row, so none).
pub(crate) fn admitted<P: PlanFacts>(plans: &P, decoder: Option<Decoder>) -> bool {
    match decoder {
        Some(Decoder::Flow | Decoder::CountedLoop) => true,
        Some(Decoder::Value) => value_admitted(plans),
        Some(Decoder::Names | Decoder::Local) => environment_admitted(plans),
        Some(Decoder::Literal) => plans.allocated() || plans.element_write(),
        Some(Decoder::Element) => element_admitted(plans),
        Some(other) => access_admitted(plans, other),
        None => false,
    }
}

/// Whether the plans admit the element rows: a typed view, a read, a store or a proved name.
fn element_admitted<P: PlanFacts>(plans: &P) -> bool {
    plans.local_element() || plans.element_read() || plans.element_store() || plans.named()
}

/// Whether the plans admit the value rows: a number, `this`, an environment slot, an edge's value or a generic comparison.
fn value_admitted<P: PlanFacts>(plans: &P) -> bool {
    plans.this() || plans.slot() || plans.host() || plans.text() || plans.generic()
}

/// Whether the plans admit the environment and frame-local rows: the caller's frame slots, a store, a slot or a cleanup.
fn environment_admitted<P: PlanFacts>(plans: &P) -> bool {
    plans.environment() || plans.store() || plans.slot() || plans.cleanup()
}

/// Whether the plans admit the access rows: properties, calls, generic operators, proved names and branch tables.
fn access_admitted<P: PlanFacts>(plans: &P, decoder: Decoder) -> bool {
    match decoder {
        Decoder::Property => plans.field() || plans.store(),
        Decoder::Call => plans.call(),
        Decoder::Generic => plans.generic(),
        Decoder::Proved => plans.unbound(),
        Decoder::WasmJump => plans.table(),
        _ => false,
    }
}

/// Whether `atom` of `program` names `length`, which a direct array answers from its record.
/// The program's own name decides, so code compiled for no particular VM (a static image's)
/// reads it as natively as a VM's own compile does.
pub fn names_length(program: &ResidualProgram, atom: Atom) -> bool {
    program.atoms.get(atom.index()) == Some("length")
}

/// Whether `instruction` is a plain read of `length`, which its lowering answers for any base
/// (`Lowering::array_length`), so the base needs no object record.
pub fn reads_length(program: &ResidualProgram, instruction: WideInstruction) -> bool {
    // Only a field op reads a `length`: `field_lookup` proves that of its reader.
    instruction.op().immediate_role() == quench_runtime::bytecode::ImmediateRole::FieldLookup
        && !instruction.writes_current_this()
        && !instruction.returns_from_frame()
        && matches!(instruction.field_lookup(), Some(FieldLookup::Atom { atom, .. }) if names_length(program, atom))
}

/// The facts of the VM a lowering specializes to, fixed when the VM is built.
#[derive(Clone, Copy)]
pub struct VmFacts {
    /// Whether the host provides the IsHTMLDDA object (`CapabilityId::IsHTMLDDA`): without
    /// it, loosely only `null` and `undefined` equal `null`.
    pub html_dda: bool,
}
