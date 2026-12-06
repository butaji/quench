//! The `Operation` enum: one variant per staged operation, with the operands a tier decodes for it.

use super::*;

/// An instruction `step` runs, with the operands a tier decoded.
#[derive(Clone, Copy)]
pub enum Operation<W, P> {
    /// Copy register `source` into `destination` with its facts.
    Move {
        destination: Register,
        source: Register,
    },
    /// Define `destination` from `constant`.
    LoadConst {
        destination: Register,
        constant: Constant,
    },
    /// Define `destination` from local slot `slot`.
    LoadLocalPlain { destination: Register, slot: u16 },
    /// Write `source` to local slot `slot`, and to `result` where the instruction has one.
    StoreLocalPlain {
        source: Register,
        slot: u16,
        result: Option<Register>,
    },
    /// Define `destination` from local slot `slot` where its binding is initialized (LoadLocal); a binding in its temporal
    /// dead zone, or a numeric target (`numeric`), leaves at the miss edge. The stencil's LOAD_CHECKED row is this
    /// operation with `numeric` false (`read_initialized_local`).
    LoadLocalChecked {
        destination: Register,
        slot: u16,
        numeric: bool,
    },
    /// Write `source` to local slot `slot` where its binding is initialized, or whatever its state where `initializing`
    /// (a declaration's own store), and to `result` where the instruction has one (StoreLocal). An assignment to a binding
    /// in its temporal dead zone leaves at the miss edge. The stencil's STORE_CHECKED row is this operation with
    /// `initializing` false (`write_initialized_local`).
    StoreLocalChecked {
        source: Register,
        slot: u16,
        result: Option<Register>,
        initializing: bool,
    },
    /// Open the temporal dead zone of local slot `slot` by writing the deleted marker (InitializeTdz).
    InitializeLocal { slot: u16 },
    /// Continue at the jump target.
    Jump,
    /// Continue at the jump target when register `register` is truthy, or when it is falsy
    /// where `taken` is false; otherwise continue after this instruction.
    JumpIf { register: Register, taken: bool },
    /// Define `destination` with the activation's `this`; where the activation does not hold it, leave at the miss edge.
    LoadThis { destination: Register },
    /// Define `destination` with the running activation's function (`Frame::callee`); where the frame holds none, leave at the miss edge.
    LoadCallee { destination: Register },
    /// A Number operation (`numeric`).
    Number(NumberOperation),
    /// Continue where register `register` is neither `null` nor `undefined`; those leave at the frame's miss edge,
    /// where the interpreter throws the TypeError (RequireObjectCoercible).
    RequireObjectCoercible { register: Register },
    /// Continue where register `register` holds an object or array record, which `RequireIteratorResult` accepts
    /// as it is; any other value leaves at the frame's miss edge, where the VM raises or reads it.
    RequireIteratorResult { register: Register },
    /// Define `destination` with the logical negation of register `source`'s truthiness.
    LogicalNot {
        destination: Register,
        source: Register,
    },
    /// Define `destination` with the `typeof` name index (int32) of register `source`'s value
    /// where its own word decides it; a heap value leaves at the frame's miss edge.
    TypeofIndex {
        destination: Register,
        source: Register,
    },
    /// Define `destination` with whether `typeof source` is the name at `index` in `TYPEOF_NAMES`,
    /// negated where `negated` (`UNARY_TYPEOF_IS`); a heap value leaves at the frame's miss edge.
    TypeofTest {
        destination: Register,
        source: Register,
        index: u64,
        negated: bool,
    },
    /// Define `destination` with the `typeof` string of register `source` (`typeof x`): the interned name where
    /// the tag or a heap value's frame kind decides it (`Frame::type_of`); a value neither decides leaves at the miss edge.
    TypeofString {
        destination: Register,
        source: Register,
    },
    /// Store `value` at dense array element `index`, under `proof`.
    IndexWrite { index: W, value: W, proof: P },
    /// A property add of `value` to the object at the record table `records`, through a site's transition `edge` (and the
    /// prototype `link` a chained site must hold), storing it in `form` (`add::site_add`). The tier names the object and
    /// site words, so one variant serves both add rows. Leaves at the miss edge where the add declines.
    #[allow(dead_code)] // no opcode decodes to it: a stencil row builds it
    AddSite {
        records: W, // AUDIT(TOD-2545 #58) open work order (do it, then delete this comment; never delete it unfixed): delete this allow and every other dead_code allow in this file, then cargo check quench-runtime and keep only the allows the compiler still flags.
        object: W,
        edge: add::Edge<W>,
        link: Option<W>,
        form: Form,
        value: W,
    },
    /// A function's inferred name `name` written to the empty name slot of function word `function`, through a site's
    /// naming edge (`naming::site_name`, the `(edge, empty)` pair). Leaves at the miss edge where the naming declines.
    #[allow(dead_code)] // no opcode decodes to it: a stencil row builds it
    NamingSite {
        records: W,
        function: W,
        naming: (add::Edge<W>, W),
        form: Form,
        name: W,
    },
    /// `value instanceof constructor` into `destination`, decided by the frame's words of both operands (`Frame::instance_of`,
    /// the walk `object::instanceof_by_words`); the frame's default leaves it to the VM's `Binary` callout.
    #[allow(dead_code)] // no opcode decodes to it: a stencil row builds it
    InstanceOf {
        destination: Register,
        value: Register,
        constructor: Register,
    },
    /// Continue where register `source` holds a direct array (`Frame::direct_array`); any other value leaves at the miss edge.
    #[allow(dead_code)] // no opcode decodes to it: a stencil row builds it
    DirectArray { source: Register },
    /// Define `destination` with the `length` of the direct array in register `source` (`Frame::array_length`).
    #[allow(dead_code)] // no opcode decodes to it: a stencil row builds it
    ArrayLength {
        destination: Register,
        source: Register,
    },
    /// Define `destination` with the `length` of the typed array in register `source` (`Frame::typed_length`).
    #[allow(dead_code)] // no opcode decodes to it: a stencil row builds it
    TypedLength {
        destination: Register,
        source: Register,
    },
    /// Append the value in register `value` to the array in register `array`, where its backing has
    /// room and is writable (`Frame::array_append`); a value the frame does not append leaves at the miss edge.
    #[allow(dead_code)] // no opcode decodes to it: a stencil row builds it
    ArrayAppend { array: Register, value: Register },
    /// The empty object, object or array literal, constant array, regexp literal, closure, literal template or string
    /// concatenation `allocation` makes, defined into `destination`; a due collection leaves at the miss edge (`Frame::allocate_value`).
    Allocate {
        destination: Register,
        allocation: Allocation,
        proof: P,
    },
    /// A `SuperConstArrayObject2` record's pair (`superinstructions`): a constant array, two `Binary`
    /// operations, then an object pair, each part's row in turn (`superinstructions::step`).
    #[cfg(not(stencil_build))]
    SuperConstArrayObject2(superinstructions::ConstArrayPair<P>),
    /// Define element `index` of the literal array in `array` as `value` (`DefineArrayElement`), a
    /// fresh hole of that array; the frame's element definer answers it (`Frame::define_element`).
    DefineElement {
        array: Register,
        index: u32,
        value: Register,
    },
    /// Continue unless an interrupt or a due collection is requested (`Frame::safepoint`).
    Safepoint { proof: P },
    /// Continue where the word `source` holds exactly `expected`, bit for bit (`guard::identity`).
    #[allow(dead_code)] // no opcode decodes to it: a tier row builds it
    GuardIdentity { source: W, expected: u64 },
    /// Continue where the code's invalidation word is zero (`guard::live`, `Frame::invalidation`).
    #[allow(dead_code)] // no opcode decodes to it: a tier row builds it
    GuardLive,
    /// Continue where the active realm's global object word is `expected` (`guard::realm`).
    #[allow(dead_code)] // no opcode decodes to it: a tier row builds it
    GuardRealm { expected: u64 },
    /// Continue where the language bits the tag of `source` decides meet `mask` (`guard::declared`).
    #[allow(dead_code)] // no opcode decodes to it: a tier row builds it
    GuardDeclared { source: W, mask: u64 },
    /// Continue where `source` is a direct object of exact `shape` whose prototype link is `link`, its record found in
    /// the object record table `records` (`guard::prototype`, `entry::shape_link_matches`).
    #[allow(dead_code)] // no opcode decodes to it: a tier row builds it
    GuardPrototype {
        source: W,
        records: W,
        shape: u64,
        link: u64,
    },
    /// Continue where `source` is a direct object of exact `shape`, its record found in the object record table `records`,
    /// in the storage `form` the entry expects (`guard::shape`): a region's entry test of a loop-invariant receiver whose
    /// shape and form its accesses keep (`base_region::proofs`).
    #[allow(dead_code)] // no opcode decodes to it: a tier row builds it
    GuardShape {
        source: W,
        records: W,
        shape: u64,
        form: object::Form,
    },
    /// Continue where the run stores specialized, the dispatch word `specialized` (`guard::stores`): a region's entry test
    /// of the stores it admits without a test of their own (`base_region::proofs`).
    #[allow(dead_code)] // no opcode decodes to it: a tier row builds it
    GuardStores { specialized: W },
    /// A taken backward edge: poll under `proof`, then count it (`guard::back_edge`).
    #[allow(dead_code)] // no opcode decodes to it: a tier row builds it
    BackEdge { proof: P },
    /// The element store's host helper for `base[key] = value`, under `proof`; the frame's miss edge takes a failed store.
    IndexSetHelper { base: W, key: W, value: W, proof: P },
    /// The name read of `atom` through cache `site` into `destination`, and `undefined` into `receiver` where it is a
    /// call's: the frame's global facts (`GlobalFrame::global_binding`) decide it, else the VM's read (`CallOut::LoadName`).
    /// A call's receiver is the VM's where a `with` scope may bind the name, so an unresolved read leaves.
    LoadName {
        destination: Register,
        atom: u32,
        site: u16,
        receiver: Option<Register>,
        proof: P,
    },
    /// Define `destination` as `undefined` (`void`).
    Void { destination: Register },
    /// The VM's unary `operator` (a `UnaryOperator`, or an internal unary test) of register `source`, defining
    /// `destination` (`CallOut::Unary`): an operator no staged row decides.
    Unary {
        destination: Register,
        source: Register,
        operator: u32,
    },
    /// ToPropertyKey of a string `source`, which is its own key; any other value leaves at the miss edge, where the
    /// VM converts it (`Vm::to_property_key`: a Number allocates, an object runs guest code).
    PropertyKey {
        destination: Register,
        source: Register,
    },
    /// `left == right` (or `===`; negated for `!=`, `!==`) where the two words decide it: the same word, two int32s,
    /// or `null` and `undefined` under `==`. Any other pair leaves at the miss edge, where the VM compares.
    Equality {
        destination: Register,
        left: Operand,
        right: Operand,
        strict: bool,
        negated: bool,
    },
    /// Any other `Binary` of two operands, each a register or a program constant (a string or BigInt relation, an
    /// arithmetic of other than Numbers, `instanceof`, `in`): the VM's own operation, a callout.
    Binary {
        destination: Register,
        left: Operand,
        right: Operand,
        operator: u32,
    },
    /// Define `destination` from environment slot `slot` (`environment::environment_slot`); a
    /// sparse storage or an internal marker leaves at the frame's miss edge.
    LoadEnvLocal { destination: Register, slot: u16 },
    /// Write `source` to environment slot `slot` (and `result` where the instruction has one); `initialize` marks a declaration.
    StoreEnvLocal {
        source: Register,
        slot: u16,
        result: Option<Register>,
        initialize: bool,
    },
    /// Define `destination` with the length of the arguments binding in local `slot`.
    ArgumentsLength { destination: Register, slot: u16 },
    /// Define `destination` with element `index` of the arguments binding in local `slot`: a keeping
    /// activation's kept value, else the frame's or the VM's read (`CallOut::ArgumentGet`).
    ArgumentGet {
        destination: Register,
        index: Register,
        slot: u16,
    },
    /// Clone the running activation's environment by environment clone plan `plan`: a frame's own
    /// environment, or an environment window's (`CallOut::CloneEnv`). Defines no register.
    CloneEnv { plan: u32 },
    /// Define `destination` with the `typeof` name of the global `atom` through cache `site`
    /// (the lane's own read); an unresolvable name is `undefined`, not an error.
    GlobalTypeof {
        destination: Register,
        atom: u32,
        site: u16,
    },
    /// SetFunctionName of the function in register `function` to the program atom `name` through cache `site`: the frame's
    /// own naming (`Frame::set_function_name`); a frame that holds none leaves at the miss edge. Defines no register.
    SetFunctionName {
        function: Register,
        name: u32,
        site: u16,
    },
    /// The global-name store of `source` to `atom` through cache `site`, an initialization
    /// where `initialize`; a binding the lane's store does not take leaves at the miss edge.
    GlobalWrite {
        source: Register,
        atom: u32,
        site: u16,
        initialize: bool,
    },
    /// Define `destination` with the script-top-level binding the declaration `declaration` names (its
    /// position in the root's global lexicals), through cache `site`; a temporal dead zone is the VM's to raise.
    GlobalLexicalLoad {
        destination: Register,
        declaration: u32,
        site: u16,
    },
    /// The store of `source` to the script-top-level binding the declaration `declaration` names, through
    /// cache `site`, an initialization where `initialize`; the VM makes it (const and dead zone rules included).
    GlobalLexicalStore {
        source: Register,
        declaration: u32,
        site: u16,
        initialize: bool,
    },
    /// An iteration or spread step (`Protocol`) over the `operands` registers, defining
    /// `destination` where it has one; the generic protocol runs guest code, a callout.
    Protocol {
        step: Protocol,
        destination: Option<Register>,
        operands: [Option<Register>; 2],
    },
    /// Define `destination` with the next key of the for-in state in register `state`; continue
    /// at the jump target once none is left.
    ForInNext {
        destination: Register,
        state: Register,
    },
    /// `base[key]` in the body of the for-in whose state register is `state`: the key's listed
    /// slot where the state's memo answers (`iteration::for_in_keyed_get`), else the element read.
    EnumeratedGet {
        destination: Register,
        state: Register,
        base: Register,
        key: Register,
    },
    /// The VM field-store helper for `object.atom = value` through cache `site`.
    #[cfg_attr(not(test), allow(dead_code))] // no tier builds it until the call-out rows land
    FieldStoreMiss {
        object: W,
        atom: u32,
        site: u16,
        value: W,
        proof: P,
    },
    /// Push the iterator in register `iterator` with its `done` register on the running cleanup
    /// stack (`Frame::iterator_push`), which closes it where the loop exits abruptly.
    IteratorCleanupPush { iterator: Register, done: Register },
    /// Pop the running cleanup stack's top entry (`Frame::iterator_pop`).
    IteratorCleanupPop,
    /// The index of the value in register `source` among the `count` program constants from `start`
    /// (`Frame::case_index`), defined into `destination`: the switch's string-case selector.
    StringCaseIndex {
        destination: Register,
        source: Register,
        start: u32,
        count: u16,
    },
    /// Suspend the activation (`Suspension`: `await`, `yield`, `yield*`) with the value of `value`, resuming with what it
    /// receives next in `destination` (`suspend::suspend`: `Frame::suspend_await`, `suspend_yield`, `suspend_yield_star`).
    #[cfg(not(stencil_build))]
    Suspend {
        kind: Suspension,
        destination: Register,
        value: Register,
    },
    // HAND-WRITTEN [list Nop]
    // Why: declares the Nop variant by hand for records a rewrite empties, so the row kind itself carries the no-op fact.
    // Delete by: a reads/writes query on the staged row (staged/effects.rs) reports an empty record, so no Nop variant is needed.
    /// Continue: a record a rewrite emptied (`Op::Nop`), which reads and writes nothing.
    Nop,
    /// The value `base.name` reads through `lookup`'s plan (`property::read_with`); the tier defines the result register.
    GetField {
        base: FieldBase,
        lookup: FieldLookup,
        destination: Register,
    },
    /// `base.atom = value` through cache `site`'s store plan (`property_write::set_field`); `base` is `this` for `None`.
    SetField {
        value: Register,
        base: Option<Register>,
        atom: u32,
        site: u16,
        strict: bool,
    },
    /// `base.atom = value` of a word no register names, of type `fact`, through cache site
    /// `site`'s store plan (`property_write::store_word`); `base` is `this` for `None`.
    StoreField {
        base: Option<Register>,
        value: W,
        fact: Type,
        atom: u32,
        site: u16,
    },
    /// The VM's read of `atom` of `object`, a value no register names, through `site` (`PropertyFrame::field_probe`).
    FieldGetHost { object: W, atom: u32, site: u16 },
    /// The VM's adding store of `value` to `atom` of `object` (`PropertyFrame::field_add`).
    #[cfg_attr(not(test), allow(dead_code))]
    FieldAdd {
        object: W,
        atom: u32,
        site: u16,
        value: W,
    },
    /// `delete base[key]` into `destination`, throwing on a refusal where `strict`
    /// (`PropertyFrame::delete_property`, else `CallOut::Delete`).
    Delete {
        destination: Register,
        base: Register,
        key: Register,
        strict: bool,
    },
    /// `base[key]` past the dense and typed element reads (`PropertyFrame::index_get_host`).
    #[cfg_attr(not(test), allow(dead_code))]
    IndexGetHost { base: W, key: W },
    /// A step of the call protocol: admission, `this` binding, the callee's window, completion (`protocol`).
    Call(CallOperation<W>),
    /// A call whose one argument register holds an iterable to spread or an array to apply
    /// (`CallSpread`, `CallArray`): the VM's call, a callout (`spread`).
    SpreadCall {
        destination: Register,
        callee: Register,
        receiver: Register,
        arguments: Arguments,
        passing: Passing,
    },
    /// `super(...)`: the VM's construction with the activation's `new.target`, a callout (`spread`).
    SuperCall {
        destination: Register,
        callee: Register,
        arguments: Arguments,
        passing: Passing,
    },
    /// Complete the activation with the value of `source` (`invoke::ret`).
    Return { source: Register },
    /// Raise register `source` (Throw). No staged row raises it: `step` leaves it `Unresolved`, so each tier keeps its throw path.
    Throw { source: Register },
    /// The value `base[key]` reads, a present dense element where the array and the key's int32
    /// are proved (`element_rows`), else the VM's read; the tier defines the result register.
    ElementRead {
        base: Register,
        key: Operand,
        destination: Register,
    },
    /// An indexed read whose base is a frame local, not a register (`GetIndex` over a numeric
    /// local operand): the tier's exact path makes it (`element_rows::step` leaves it unresolved).
    ElementReadOperand {
        destination: Register,
        base: Operand,
        key: Operand,
    },
    /// A numeric increment or decrement whose result goes to the frame local `local` instead of a
    /// register (`IncDec` with a numeric local target): the tier's exact path makes it.
    IncDecLocal {
        local: Register,
        source: Register,
        decrement: bool,
    },
    /// `base[key] = value`, replacing a present dense element in place where the array owns its
    /// backing alone and the value needs no barrier log, else the VM's store.
    ElementWrite {
        value: Register,
        base: Register,
        key: Register,
        strict: bool,
    },
    /// Define `destination` from the capture `slot`, `depth` scopes out, or from the root environment's projected
    /// binding where `root` (`Frame::capture_slot`). The decode never names a root; only a tier that found the walk end at one does.
    LoadCapture {
        destination: Register,
        depth: u16,
        slot: u16,
        root: bool,
    },
    /// Store `source` to the capture `slot`, `depth` scopes out (`Frame::store_capture`).
    StoreCapture {
        source: Register,
        depth: u16,
        slot: u16,
    },
    /// `left` compared with `right` (`Comparison`), jumping to the target when the comparison
    /// holds, or fails where `negate` (`JumpBinaryFalse`); otherwise continue after it.
    CompareJump {
        comparison: Comparison,
        left: Operand,
        right: Operand,
        negate: bool,
    },
    /// A Wasm float, float conversion or select (`wasm_float`); the frame's Wasm words decide it.
    #[cfg(not(stencil_build))]
    WasmFloat(wasm_float::WasmFloatOperation),
    /// A Wasm i32 or i64 register or immediate operator (`wasm_int`), which the row answers from its words.
    #[cfg(not(stencil_build))]
    WasmInt(wasm_int::WasmIntOperation),
    /// A Wasm i32 conditional jump or fused add-and-jump over int32 operands (`wasm_jump`).
    #[cfg(not(stencil_build))]
    WasmJump(WasmJump),
    /// A Wasm branch table: control goes to the entry its index picks (`Edge::Entry`, `wasm_jump`).
    #[cfg(not(stencil_build))]
    BranchTable(BranchTable),
    /// A Wasm global's load or store, or a register window's fill (`wasm_state`).
    #[cfg(not(stencil_build))]
    WasmState(wasm_state::WasmStateOperation),
    /// A Wasm direct load or store of the function's memory (`wasm_access`).
    #[cfg(not(stencil_build))]
    WasmAccess(wasm_access::WasmAccessOperation),
    /// A Wasm SIMD operator or byte shuffle on the lane's vector registers (`wasm_simd`).
    #[cfg(not(stencil_build))]
    WasmVector(wasm_simd::VectorOperation),
    /// The tier prologue of a frameless activation of `function` with `parameters` parameters (`TierPrologue`, a lane's
    /// synthetic record): the JavaScript tier enters it, and the activation continues where that completes it.
    Prologue { function: u32, parameters: u16 },
    /// The prologue of a specialized body of `function` (`BodyEntry`, a lane's synthetic record): the body
    /// runs on the activation's registers, binding `this` where `binds_this` (`prologue::PrologueFrame::body_entry`).
    BodyEntry { function: u32, binds_this: bool },
}
