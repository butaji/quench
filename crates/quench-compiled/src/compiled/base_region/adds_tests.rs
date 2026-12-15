use crate::compiled_unit_tests::compiled_base_region_fixtures::*;
use quench_bjit::numeric;
use quench_bjit::{HOLES, padded_holes};
use quench_runtime::staged::Form;
use quench_runtime::staged::add_plan::AddSite;
use quench_bjit::numeric::{Kind, Place};

use crate::compiled::base_region::adds::*;
use numeric::site_bits::{ADD_LINK_AT, ADD_OBJECT_AT, site_edge};
use quench_runtime::staged::add_plan::Transition;

fn add(link: Option<u32>) -> Add {
    Add {
        site: AddSite {
            transition: Transition {
                before: quench_edge::ShapeId::from_raw(5),
                after: quench_edge::ShapeId::from_raw(9),
                slot: 2,
                layouts: [5, 9].map(quench_edge::LayoutId::from_raw),
            },
            link,
            depth: 3,
        },
        form: Form::Arena,
        this: false,
    }
}

/// The holes carry what `heap_rows::add_row` unpacks: shapes, value offset, slot, link and object offset.
#[test]
fn the_holes_pack_the_transition_the_row_unpacks() {
    let [shapes, value, site, ..] = add(Some(0xABC)).holes(24, 16);
    assert_eq!((site_edge(shapes, site), value), ([5, 9, 2], 16));
    let link_mask = (1 << numeric::site_bits::ADD_LINK_BITS) - 1;
    assert_eq!(
        ((site >> ADD_LINK_AT) & link_mask, site >> ADD_OBJECT_AT),
        (0xABC, 24)
    );
}

/// Only a chained add (a store) holds a prototype-layout dependency, on the chain its proof read.
#[test]
fn a_chained_add_holds_its_proofs_chain_and_a_define_none() {
    assert_eq!(
        add(Some(1)).chain(),
        Some(quench_runtime::code_dependencies::PrototypeChain { link: 1, depth: 3 })
    );
    assert_eq!(add(None).chain(), None);
}
