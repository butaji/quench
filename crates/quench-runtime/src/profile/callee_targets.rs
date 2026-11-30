//! Execution profiling: callee targets.

use super::*;

impl Profile {
    #[inline(always)]
    pub fn method_args(&mut self, argc: usize) {
        #[cfg(feature = "profile-aggregate")]
        {
            self.method_argc[argc.min(8)] += 1;
        }
        #[cfg(not(feature = "profile-aggregate"))]
        let _ = argc;
    }

    #[inline(always)]
    pub fn call_source(&mut self, source: CallSource) {
        #[cfg(feature = "profile-aggregate")]
        {
            self.call_sources[source as usize] += 1;
        }
        #[cfg(not(feature = "profile-aggregate"))]
        let _ = source;
    }

    #[inline(always)]
    pub fn call_target(&mut self, target: usize, argc: usize) {
        #[cfg(feature = "profile-aggregate")]
        {
            self.call_targets[target] += 1;
            self.call_target_argc[target][argc.min(8)] += 1;
        }
        #[cfg(not(feature = "profile-aggregate"))]
        let _ = (target, argc);
    }

    #[inline(always)]
    pub fn terminal_call(&mut self, kind: TerminalCall) {
        #[cfg(feature = "profile-aggregate")]
        {
            self.terminal_calls[kind as usize] += 1;
        }
        #[cfg(not(feature = "profile-aggregate"))]
        let _ = kind;
    }
}
