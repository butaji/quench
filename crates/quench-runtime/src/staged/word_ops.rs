//! The pure word and bool operations the interpreter's stage (`Concrete`, `staged/concrete.rs`) and
//! the stencil's stage (`StencilStage`, `quench-bjit/stencils/stage.rs`) both define. Each stage
//! expands `word_stage_ops!()` inside its own `impl Stage` block, so every body is compiled into
//! that stage's rows and stays `#[inline(always)]`.

/// ToBoolean of the Number whose IEEE double bits are `bits`: the one definition of `number_truthy` at f64.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn number_truthy_bits(bits: u64) -> bool {
    crate::vm::operations::number_truthiness(&mut crate::vm::operations::NumberF64Stage, f64::from_bits(bits))
}

/// The `Stage` methods whose bodies are identical in every stage whose `Word` is `u64` and whose
/// `Cond` is `bool`. Expanding them in both impls keeps one definition of each rule. It is sound
/// because each body reads only its arguments and the stage's own `read`, `write` and `load_u64`
/// (which address the same bytes in every stage), and `number_truthy` reads only the stateless unit
/// `NumberF64Stage`, so the same tokens mean the same operation in each stage. The 64-bit operators
/// and float conversions are `Stage` defaults over `Machine::operate` and `convert`, and the other
/// `*_imm` operations derive from `imm_word` in `Stage` itself; `uextend32` stays in each impl.
macro_rules! word_stage_ops {
    () => {
        #[inline]
        fn imm_word(&mut self, imm: u64) -> u64 {
            imm
        }
        #[inline]
        fn eq(&mut self, a: u64, b: u64) -> bool {
            a == b
        }
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        fn sar32_imm(&mut self, a: u64, shift: u32) -> u64 {
            u64::from(((a as u32 as i32) >> shift) as u32)
        }
        #[inline]
        fn ult(&mut self, a: u64, b: u64) -> bool {
            a < b
        }
        #[inline]
        fn select(&mut self, cond: bool, then: u64, otherwise: u64) -> u64 {
            if cond { then } else { otherwise }
        }
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        fn not(&mut self, cond: bool) -> bool {
            !cond
        }
        #[inline]
        fn any(&mut self, a: bool, b: bool) -> bool {
            a | b
        }
        #[inline]
        fn pick(&mut self, cond: bool, then: bool, otherwise: bool) -> bool {
            if cond { then } else { otherwise }
        }
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        fn number_truthy(&mut self, bits: u64) -> bool {
            crate::staged::word_ops::number_truthy_bits(bits)
        }
        #[inline]
        fn constant(&mut self, bits: u64) -> u64 {
            bits
        }
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        fn load_table(&mut self, at: Access, address: u64) -> u64 {
            self.load_u64(at, address, 0)
        }
        #[inline]
        fn f64_from_bits(&mut self, bits: u64) -> u64 {
            bits
        }
        #[cfg_attr(not(quench_unoptimized), inline(always))]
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
        #[cfg_attr(not(quench_unoptimized), inline(always))]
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
