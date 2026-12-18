use super::*;

fn check_projection<M: LiveMask>(width: usize) {
    for index in 0..RegisterSet::BITS as usize {
        let bit = RegisterSet::bit(index);
        let mask = M::narrow(bit);
        let expected = if index < width {
            bit
        } else {
            RegisterSet::BOTTOM
        };
        assert_eq!(mask.into(), expected);
        let base = Register::from_raw(index as u16);
        assert_eq!(M::single(base).into(), expected);
        for count in [0, 1, 63, 64, 65, 127, 128, 129, u16::MAX] {
            let wide = RegisterSet::window(base, count);
            assert_eq!(M::window(base, count).into(), M::narrow(wide).into());
        }
        let next = RegisterSet::bit((index + 1) % RegisterSet::BITS as usize);
        let narrowed = M::narrow(next);
        assert_eq!(mask.join(narrowed).into(), M::narrow(bit.join(next)).into());
        assert_eq!(
            mask.meet(!narrowed).into(),
            M::narrow(bit.meet(!next)).into()
        );
        assert_eq!((!mask).into(), M::narrow(!bit).into());
    }
}

#[test]
fn transfer_operations_commute_with_width_projection() {
    check_projection::<Narrow<u64>>(64);
    check_projection::<Narrow<u128>>(128);
    check_projection::<RegisterSet>(RegisterSet::BITS as usize);
}
