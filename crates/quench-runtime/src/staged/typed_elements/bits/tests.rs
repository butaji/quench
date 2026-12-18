use super::*;

#[test]
fn one_based_offsets_preserve_neighbors_and_both_initial_values() {
    let mut stage = crate::staged::tests::stage();
    for initial in [true, false] {
        let bits = Bits::new(initial);
        let mut bytes = [0u8; 625];
        let base = bytes.as_mut_ptr() as u64;
        let mut expected = [initial; 5000];
        for index in [1, 2, 8, 9, 4999, 5000, 9, 1, 8, 5000] {
            let value = &mut expected[index - 1];
            *value = !*value;
            bits.write(&mut stage, base, index as u64, *value);
            bits.write(&mut stage, base, index as u64, *value);
            for (offset, &flag) in expected.iter().enumerate() {
                assert_eq!(bits.read(&mut stage, base, offset as u64 + 1), flag as u64);
            }
        }
    }
}
