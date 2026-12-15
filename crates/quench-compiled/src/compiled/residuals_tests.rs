use crate::compiled_ext_traits::*;
use quench_emit::{FunctionBuilderContext};
use std::rc::Rc;

#[test]
fn category_names_are_the_corpus_names() {
    assert_eq!(
        crate::compiled::residuals::NAMES,
        quench_tier_corpus::residuals::CATEGORIES
    );
}
