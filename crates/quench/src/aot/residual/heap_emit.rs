//! The heap's code in a residual function (`emit`, `heap`): an object is the address of its
//! fields, a word each at the offset of its place in the class; a construction bumps the
//! arena and calls the constructor with the object as its first parameter; a field is one load
//! or store; parameters and calls pass numbers in their kind's register and objects as addresses.
use super::emit::{Emitter, Held};
use super::kinds::{self, Val};
use super::lower::{Edge, Key};
use quench_layers::engine::NATIVE_FUNCTION_NAMESPACE;
use quench_runtime::bytecode::{ConstructArguments, FieldLookup, Op, RegisterWindow, WideInstruction};
use quench_runtime::cranelift_codegen::ir::{self, InstBuilder, MemFlagsData};

impl Emitter<'_, '_> {
    /// `null`: the address 0.
    pub(super) fn null(&mut self) -> Held {
        Held::Pointer(self.b.ins().iconst(self.module.pointer, 0))
    }

    /// Binds the function's parameters: its `this` first where it is an object, then each
    /// parameter of a number or object kind.
    pub(super) fn parameters(&mut self, entry: ir::Block) -> Result<(), String> {
        let mut next = self.b.block_params(entry).to_vec().into_iter();
        if self.kinds.this.is_pointer() {
            let this = next.next().ok_or("a constructor without its object")?;
            let var = self.vars.get(self.b, Key::This);
            self.b.def_var(var, this);
        }
        for (slot, kind) in self.kinds.params.clone().iter().enumerate() {
            if *kind == Val::Line {
                // A line parameter is its bytes and their length, as a listener's caller passes it.
                let bytes = next.next().ok_or("a line parameter without its bytes")?;
                let length = next.next().ok_or("a line parameter without its length")?;
                self.write(slot, kind, Held::Bytes(bytes, length));
                continue;
            }
            let held = match (kind.rank(), kind.is_pointer()) {
                (Some(rank), _) => Held::Number(next.next().ok_or("a parameter without its value")?, rank),
                (None, true) => Held::Pointer(next.next().ok_or("a parameter without its value")?),
                (None, false) if *kind == Val::Boolean => Held::Boolean(next.next().ok_or("a parameter without its value")?),
                _ => continue,
            };
            self.write(slot, kind, held);
        }
        Ok(())
    }

    /// The address of field `atom` of the object `base` of kind `object` (one class, or a union whose
    /// classes keep it at one place), and the field's kind.
    fn field_at(&mut self, base: ir::Value, object: &Val, atom: u32) -> Result<(ir::Value, Val), String> {
        let classes: Vec<u32> = match object {
            Val::Union(classes) => classes.to_vec(),
            object => vec![object.class().ok_or("a field of no object")?],
        };
        let (offset, kind) = self.module.analysis.field_place(&classes, atom)?;
        Ok((self.b.ins().iadd_imm_s(base, offset as i64), kind))
    }

    /// A field store: `held`, of kind `value`, at its field of the object `this` or a register holds.
    pub(super) fn store_field(&mut self, state: &[Val], instruction: WideInstruction) -> Result<(), String> {
        let (base, target) = match instruction.op() {
            Op::SetThisField => {
                let var = self.vars.get(self.b, Key::This);
                (self.b.use_var(var), self.kinds.this.clone())
            }
            _ => {
                let kind = kinds::register(state, instruction.register_b())?;
                if matches!(kind, Val::Prototype(_) | Val::Literal(_)) { return Ok(()); }
                let Held::Pointer(base) = self.read(usize::from(instruction.register_b()), &kind) else { return Err("a field store to no object".into()) };
                (base, kind)
            }
        };
        // A store to a prototype writes a method, a Static fact the build folded (`heap::Facts::methods`).
        let (address, field) = self.field_at(base, &target, instruction.atom_index())?;
        let kind = kinds::register(state, instruction.register_a())?;
        let value = match (self.read(usize::from(instruction.register_a()), &kind), field.rank()) {
            (Held::Number(value, from), Some(rank)) => self.widen(value, from, rank),
            (Held::Pointer(value), None) if field.is_pointer() => value,
            _ => return Err(format!("a store of {kind:?} to a field of {field:?}")),
        };
        self.b.ins().store(MemFlagsData::trusted(), value, address, 0);
        Ok(())
    }

    /// A field read: of an object (one load), or of a host object (`process.argv.length`).
    pub(super) fn get_field(&mut self, pc: usize, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let Some(FieldLookup::Atom { atom, base, .. }) = instruction.field_lookup() else { return Err("a field read by site".into()) };
        // A method or a prototype the build knows whole: no code.
        if matches!(self.after(pc)?[usize::from(instruction.result_register())], Val::Closure(_) | Val::Prototype(_) | Val::Method(_)) { return Ok(Held::Known); }
        let (kind, held) = match base.register_index() {
            Some(register) => { let kind = kinds::register(state, register)?; let held = self.read(usize::from(register), &kind); (kind, held) }
            None => (self.kinds.this.clone(), self.this()),
        };
        if kind.class().is_none() && !matches!(kind, Val::Union(_)) {
            return Ok(match self.after(pc)?[usize::from(instruction.result_register())] {
                Val::Int32 => Held::Number(self.edge_call(Edge::ArgumentCount, &[])[0], kinds::RANK_INT32),
                _ => Held::Known,
            });
        }
        let Held::Pointer(base) = held else { return Err("a field of no object".into()) };
        let (address, field) = self.field_at(base, &kind, atom)?;
        self.load_word(address, &field)
    }

    /// A construction of a known function: an object of its class from the arena, which the
    /// function then fills as its `this`.
    pub(super) fn construct(&mut self, pc: usize, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let Val::Closure(class) = kinds::register(state, instruction.register_b())? else { return Err("a construction of no known function".into()) };
        let ConstructArguments::Registers(window) = instruction.construct_arguments() else { return Err("a construction with spread arguments".into()) };
        let object = self.allocate(pc, self.module.analysis.object_bytes(class));
        self.tag(object, class);
        self.call_function(state, class, Some(object), window)?;
        Ok(Held::Pointer(object))
    }

    /// A call of a known function with the registers of `window` and, for a constructor, its object.
    pub(super) fn call_function(&mut self, state: &[Val], function: u32, this: Option<ir::Value>, window: RegisterWindow) -> Result<Held, String> {
        let callee = self.module.analysis.functions.get(function as usize).and_then(Option::as_ref).ok_or("a call of an unreached function")?;
        let (index, signature) = self.module.declared.get(function as usize).cloned().flatten().ok_or("a call of an undeclared function")?;
        let mut arguments: Vec<ir::Value> = this.filter(|_| callee.this.is_pointer()).into_iter().collect();
        for (at, param) in callee.params.iter().enumerate() {
            if param.rank().is_none() && !param.is_pointer() && *param != Val::Boolean {
                continue;
            }
            let held = match window.count > at as u16 {
                true => { let kind = kinds::register(state, window.base + at as u16)?; self.read(usize::from(window.base) + at, &kind) }
                false => Held::Known,
            };
            arguments.push(match (held, param.rank()) {
                (Held::Number(value, from), Some(rank)) => self.widen(value, from, rank),
                (Held::Pointer(value) | Held::Boolean(value), None) => value,
                _ => return Err(format!("a parameter of {param:?} passed another kind")),
            });
        }
        let name = self.b.func.declare_imported_user_function(ir::UserExternalName::new(NATIVE_FUNCTION_NAMESPACE, index));
        let signature = self.b.import_signature(signature);
        let callee_ref = self.b.import_function(ir::ExtFuncData { name: ir::ExternalName::user(name), signature, colocated: true, patchable: false });
        let call = self.b.ins().call(callee_ref, &arguments);
        let result = self.b.inst_results(call).first().copied();
        Ok(match (callee.returns.rank(), result) {
            (Some(rank), Some(value)) => Held::Number(value, rank),
            (None, Some(value)) if callee.returns.is_pointer() => Held::Pointer(value),
            (None, Some(value)) if callee.returns == Val::Boolean => Held::Boolean(value),
            _ => Held::Known,
        })
    }

}
