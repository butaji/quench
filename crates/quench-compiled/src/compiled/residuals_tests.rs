use crate::compiled_ext_traits::*;
use quench_emit::codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use quench_runtime::trace::Trace;

#[test]
fn category_names_are_the_corpus_names() {
    assert_eq!(
        crate::compiled::residuals::NAMES,
        quench_tier_corpus::residuals::CATEGORIES
    );
}
