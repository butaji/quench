//! Exact Lua numeric math intrinsic fast paths (`ExactUnary`, `ExactMin`, `ExactMax`).

use super::*;
use crate::staged::host_rows::ExactUnary;

impl Vm {
    pub(super) fn intrinsic_exact_unary(&mut self, args: &[Value], op: ExactUnary) -> Option<Value> {
        use crate::staged::host_rows::ParsedNumber;
        let v = *args.first()?;
        let exact = self.as_exact_int64(v);
        let number = match exact {
            Some(n) => ParsedNumber::Int(n),
            None => ParsedNumber::Float(v.as_number()?),
        };
        let out = match op.apply(number) {
            ParsedNumber::Int(n) if exact == Some(n) => v,
            ParsedNumber::Int(n) => self.exact_int64(n),
            ParsedNumber::Float(n) => Value::from_float_bits64(n.to_bits()),
        };
        self.reset_extra_returns_if_set();
        Some(out)
    }

    pub(super) fn intrinsic_exact_extreme(&mut self, args: &[Value], maximum: bool) -> Option<Value> {
        let &[left, right] = args else {
            return None;
        };
        let (lf, rf) = (left.as_number()?, right.as_number()?);
        let take_right = (maximum && rf > lf) || (!maximum && rf < lf);
        self.reset_extra_returns_if_set();
        Some(if take_right { right } else { left })
    }
}
