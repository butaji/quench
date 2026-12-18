use super::*;

#[test]
fn rungs_are_a_chain_lattice() {
    quench_rows::lattice::assert_laws(&[Rung::Empty, Rung::Mono, Rung::Poly, Rung::Mega]);
}
