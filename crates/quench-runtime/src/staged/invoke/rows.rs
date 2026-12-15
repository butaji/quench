use super::*;

impl<W, P> Operation<W, P> {
    /// Whether a tier of `facts` lowers the call or return this row is (`Invocation::admits`: a
    /// return's register is one the tier holds, and it completes by status); `None` for any other
    /// row.
    pub fn admitted(&self, facts: CallFacts) -> Option<bool> {
        match self {
            Self::Call(CallOperation::Site(site)) => Some(site.admits(facts)),
            Self::Return { source } => Some(facts.activates && facts.holds(*source)),
            _ => None,
        }
    }
}
