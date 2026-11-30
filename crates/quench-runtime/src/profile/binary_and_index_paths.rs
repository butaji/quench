//! Execution profiling: binary and index paths.

use super::*;

impl Profile {
    #[inline(always)]
    pub fn operand(&mut self, tag: usize) {
        #[cfg(feature = "profile-aggregate")]
        {
            self.operand_tags[tag] += 1;
        }
        #[cfg(not(feature = "profile-aggregate"))]
        let _ = tag;
    }

    #[inline(always)]
    pub fn binary(&mut self, op: usize, left: u16, right: u16) {
        #[cfg(feature = "profile-aggregate")]
        {
            self.binary_ops[op] += 1;
            let left = crate::bytecode::Operand(left).tag() as usize;
            let right = crate::bytecode::Operand(right).tag() as usize;
            if self.binary_operand_modes.is_empty() {
                self.binary_operand_modes.resize(
                    BINARY_OPERATOR_COUNT
                        * crate::bytecode::OperandKind::COUNT
                        * crate::bytecode::OperandKind::COUNT,
                    0,
                );
            }
            let operand_kinds = crate::bytecode::OperandKind::COUNT;
            self.binary_operand_modes
                [op * operand_kinds * operand_kinds + left * operand_kinds + right] += 1;
        }
        #[cfg(not(feature = "profile-aggregate"))]
        let _ = (op, left, right);
    }

    #[cfg(feature = "profile-aggregate")]
    #[inline(always)]
    pub fn binary_value_path(
        &mut self,
        op: usize,
        left: crate::value::ProfileKind,
        right: crate::value::ProfileKind,
        path: BinaryValuePath,
    ) {
        self.binary_value_paths[op][left as usize][right as usize][path as usize] += 1;
    }

    #[cfg(feature = "profile-aggregate")]
    #[inline(always)]
    pub fn index_get(&mut self, kind: usize) {
        self.index_gets[kind] += 1;
    }

    #[cfg(feature = "profile-aggregate")]
    #[inline(always)]
    pub fn index_set(&mut self, kind: usize) {
        self.index_sets[kind] += 1;
    }

    #[cfg(feature = "profile-aggregate")]
    #[inline(always)]
    pub fn array_write_ownership(&mut self, shared: bool) {
        self.array_write_ownership[usize::from(shared)] += 1;
    }

    #[cfg(feature = "profile-aggregate")]
    #[inline(always)]
    pub fn index_dispatch(&mut self, set: bool, numeric: bool) {
        self.index_dispatches[usize::from(set) * 2 + usize::from(numeric)] += 1;
    }

    #[cfg(feature = "profile-aggregate")]
    #[inline(always)]
    pub fn numeric_binary_path(&mut self, op: usize, hit: bool, integer_pair: bool) {
        let path = if hit {
            0
        } else if integer_pair {
            1
        } else {
            2
        };
        self.numeric_binary_paths[path][op] += 1;
    }

    #[cfg(feature = "profile-aggregate")]
    #[inline(always)]
    pub fn branch_value(&mut self, kind: usize, truthy: bool) {
        self.branch_values[usize::from(truthy)][kind] += 1;
    }
}
