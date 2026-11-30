//! The code of unions and masked indexes in a residual function (`union`): a tagged class's
//! construction stores its class word; a method call on a union compares the receiver's class
//! word with each class but the last and calls that class's closure directly (the union is the
//! exact set of classes, so the last needs no test); an element at a masked index is one load
//! at the literal's address plus the index's words.
use super::emit::{Emitter, Held};
use super::heap::FIELD_BYTES;
use super::kinds::{self, Val};
use super::lower::rank_type;
use quench_runtime::bytecode::{RegisterWindow, WideInstruction};
use quench_runtime::cranelift_codegen::ir::{self, condcodes::IntCC, types, InstBuilder, MemFlagsData};

/// The shift from an element index to its byte offset: elements are words.
const WORD_SHIFT: i64 = FIELD_BYTES.trailing_zeros() as i64;

impl Emitter<'_, '_> {
    /// Stores `class` in the class word of `object` where the class is tagged.
    pub(super) fn tag(&mut self, object: ir::Value, class: u32) {
        if self.module.analysis.is_tagged(class) {
            let word = self.b.ins().iconst(self.module.pointer, i64::from(class));
            self.b.ins().store(MemFlagsData::trusted(), word, object, 0);
        }
    }

    /// An element of the array literal `array` of kind `element` (`union::masked_element`) at the
    /// index the register `index` holds, which a mask keeps below its length.
    pub(super) fn masked_element(&mut self, array: ir::Value, index: u16, element: &Val, state: &[Val]) -> Result<Held, String> {
        let kind = kinds::register(state, index)?;
        let Held::Number(index, _) = self.read(usize::from(index), &kind) else { return Err("a masked index that is no number".into()) };
        let wide = self.b.ins().uextend(self.module.pointer, index);
        let offset = self.b.ins().ishl_imm_s(wide, WORD_SHIFT);
        let address = self.b.ins().iadd(array, offset);
        self.load_word(address, element)
    }

    /// A call of method `atom` of the union the receiver register holds: one direct call per class,
    /// picked by its class word, each with the receiver as `this`.
    pub(super) fn dispatch(&mut self, pc: usize, state: &[Val], instruction: WideInstruction, atom: u32) -> Result<Held, String> {
        let receiver = instruction.register_c();
        let targets = super::union::targets(&self.context(), state, pc, instruction, atom)?;
        let kind = kinds::register(state, receiver)?;
        let Held::Pointer(object) = self.read(usize::from(receiver), &kind) else { return Err("a union in no pointer".into()) };
        let returns = targets.iter().fold(Val::Unset, |kind, (_, function)| {
            kind.join(&self.module.analysis.functions[*function as usize].as_ref().map_or(Val::Unset, |known| known.returns.clone()))
        });
        let param = match (returns.rank(), returns.is_pointer(), &returns) {
            (Some(rank), ..) => Some(rank_type(rank)),
            (None, true, _) => Some(self.module.pointer),
            (None, false, Val::Boolean) => Some(types::I8),
            _ => None,
        };
        let merge = self.b.create_block();
        if let Some(ty) = param { self.b.append_block_param(merge, ty); }
        let word = self.b.ins().load(self.module.pointer, MemFlagsData::trusted(), object, 0);
        let window = instruction.call_window();
        let (last, tested) = targets.split_last().ok_or("a union's method with no class")?;
        for (class, function) in tested {
            let (arm, next) = (self.b.create_block(), self.b.create_block());
            let is = self.b.ins().icmp_imm_s(IntCC::Equal, word, i64::from(*class));
            self.b.ins().brif(is, arm, &[], next, &[]);
            self.b.switch_to_block(arm);
            self.arm(state, *function, object, window, &returns, merge)?;
            self.b.switch_to_block(next);
        }
        self.arm(state, last.1, object, window, &returns, merge)?;
        self.b.switch_to_block(merge);
        let value = self.b.block_params(merge).first().copied();
        Ok(match (value, returns.rank()) {
            (Some(value), Some(rank)) => Held::Number(value, rank),
            (Some(value), None) if returns.is_pointer() => Held::Pointer(value),
            (Some(value), None) => Held::Boolean(value),
            (None, _) => Held::Known,
        })
    }

    /// One class's arm of a dispatch: the direct call of `function`, its value as `returns` holds it, then on to `merge`.
    fn arm(&mut self, state: &[Val], function: u32, object: ir::Value, window: RegisterWindow, returns: &Val, merge: ir::Block) -> Result<(), String> {
        let held = self.call_function(state, function, Some(object), window)?;
        let value = match (held, returns.rank()) {
            (Held::Number(value, from), Some(rank)) => Some(self.widen(value, from, rank)),
            (Held::Pointer(value) | Held::Boolean(value), None) => Some(value),
            (Held::Known, None) => None,
            _ => return Err("a union's methods that return unlike values".into()),
        };
        self.b.ins().jump(merge, &value.into_iter().map(ir::BlockArg::Value).collect::<Vec<_>>());
        Ok(())
    }
}
