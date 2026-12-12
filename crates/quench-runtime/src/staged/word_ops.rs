//! The pure word and bool operations the interpreter's stage (`Concrete`, `staged/concrete.rs`) and
//! the stencil's stage (`StencilStage`, `quench-bjit/stencils/stage.rs`) both define. Each stage
//! expands `word_stage_ops!()` inside its own `impl Stage` block, so every body is compiled into
//! that stage's rows and stays `#[inline(always)]`.

/// The `Stage` methods whose bodies are identical in every stage whose `Word` is `u64` and whose
/// `Cond` is `bool`. Expanding them in both impls keeps one definition of each rule. It is sound
/// because each body reads only its arguments and the stage's own `read`, `write` and `load_u64`
/// (which address the same bytes in every stage), and `number_truthy` reads only the stateless unit
/// `NumberF64Stage`, so the same tokens mean the same operation in each stage. The other `*_imm`
/// operations derive from `imm_word` in `Stage` itself; `uextend32` stays in each impl.
macro_rules! word_stage_ops {
    () => {
        #[inline(always)]
        fn add(&mut self, a: u64, b: u64) -> u64 {
            a.wrapping_add(b)
        }
        #[inline(always)]
        fn or(&mut self, a: u64, b: u64) -> u64 {
            a | b
        }
        #[inline(always)]
        fn and(&mut self, a: u64, b: u64) -> u64 {
            a & b
        }
        #[inline(always)]
        fn shr(&mut self, a: u64, b: u64) -> u64 {
            a.wrapping_shr(b as u32)
        }
        #[inline(always)]
        fn imm_word(&mut self, imm: u64) -> u64 {
            imm
        }
        #[inline(always)]
        fn mul_imm(&mut self, a: u64, imm: impl Into<u64>) -> u64 {
            a.wrapping_mul(imm.into())
        }
        #[inline(always)]
        fn eq(&mut self, a: u64, b: u64) -> bool {
            a == b
        }
        #[inline(always)]
        fn sar32_imm(&mut self, a: u64, shift: u32) -> u64 {
            u64::from(((a as u32 as i32) >> shift) as u32)
        }
        #[inline(always)]
        fn ult(&mut self, a: u64, b: u64) -> bool {
            a < b
        }
        #[inline(always)]
        fn sub(&mut self, a: u64, b: u64) -> u64 {
            a.wrapping_sub(b)
        }
        #[inline(always)]
        fn select(&mut self, cond: bool, then: u64, otherwise: u64) -> u64 {
            if cond { then } else { otherwise }
        }
        #[inline(always)]
        fn not(&mut self, cond: bool) -> bool {
            !cond
        }
        #[inline(always)]
        fn any(&mut self, a: bool, b: bool) -> bool {
            a | b
        }
        #[inline(always)]
        fn pick(&mut self, cond: bool, then: bool, otherwise: bool) -> bool {
            if cond { then } else { otherwise }
        }
        #[inline(always)]
        fn number_truthy(&mut self, bits: u64) -> bool {
            crate::vm::operations::number_truthiness(
                &mut crate::vm::operations::NumberF64Stage,
                f64::from_bits(bits),
            )
        }
        #[inline(always)]
        fn constant(&mut self, bits: u64) -> u64 {
            bits
        }
        #[inline(always)]
        fn load_table(&mut self, at: Access, address: u64) -> u64 {
            self.load_u64(at, address, 0)
        }
        #[inline(always)]
        fn load_i8(&mut self, _at: Access, base: u64, offset: i32) -> u64 {
            u64::from(self.read::<i8>(base, offset) as i32 as u32)
        }
        #[inline(always)]
        fn load_i16(&mut self, _at: Access, base: u64, offset: i32) -> u64 {
            u64::from(self.read::<i16>(base, offset) as i32 as u32)
        }
        #[inline(always)]
        fn load_i32(&mut self, _at: Access, base: u64, offset: i32) -> u64 {
            u64::from(self.read::<u32>(base, offset))
        }
        #[inline(always)]
        fn load_f32(&mut self, _at: Access, base: u64, offset: i32) -> u64 {
            u64::from(self.read::<u32>(base, offset))
        }
        #[inline(always)]
        fn load_f64(&mut self, _at: Access, base: u64, offset: i32) -> u64 {
            self.read::<u64>(base, offset)
        }
        #[inline(always)]
        fn f64_from_bits(&mut self, bits: u64) -> u64 {
            bits
        }
        #[inline(always)]
        fn store_u8(&mut self, _at: Access, base: u64, offset: i32, value: u64) {
            self.write(base, offset, value as u8)
        }
        #[inline(always)]
        fn store_u16(&mut self, _at: Access, base: u64, offset: i32, value: u64) {
            self.write(base, offset, value as u16)
        }
        #[inline(always)]
        fn store_f32(&mut self, _at: Access, base: u64, offset: i32, value: u64) {
            self.write(base, offset, value as u32)
        }
        #[inline(always)]
        fn store_f64(&mut self, _at: Access, base: u64, offset: i32, value: u64) {
            self.write(base, offset, value)
        }
        #[inline(always)]
        fn f32_to_f64(&mut self, a: u64) -> u64 {
            f64::from(f32::from_bits(a as u32)).to_bits()
        }
        #[inline(always)]
        fn f64_to_f32(&mut self, a: u64) -> u64 {
            u64::from((f64::from_bits(a) as f32).to_bits())
        }
        #[inline(always)]
        fn choose(
            &mut self,
            cond: bool,
            then: impl FnOnce(&mut Self) -> u64,
            otherwise: impl FnOnce(&mut Self) -> u64,
        ) -> u64 {
            if cond { then(self) } else { otherwise(self) }
        }
        /// The branch `cond` takes, its leaving kept as its `None`: a default `Cell` flag and closure
        /// frame would cost each staged `pop()` a call, which a stencil may not make.
        #[inline(always)]
        fn choose_leaving(
            &mut self,
            cond: bool,
            then: impl FnOnce(&mut Self) -> Option<u64>,
            otherwise: impl FnOnce(&mut Self) -> Option<u64>,
        ) -> Option<u64> {
            if cond { then(self) } else { otherwise(self) }
        }
    };
}

// Re-exported so each stage names the macro by path (`word_ops::word_stage_ops!()`), which needs no
// textual order between the mounts.
pub(crate) use word_stage_ops;
