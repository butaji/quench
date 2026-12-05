use super::*;

/// The catalog's ops, in row order, that a predicate selects.
fn selected(predicate: impl Fn(Op) -> bool) -> Vec<Op> {
    (0..Op::COUNT)
        .filter_map(Op::from_index)
        .filter(|&op| predicate(op))
        .collect()
}

/// The local and name roles select exactly the ops their emitters and matches replaced.
#[test]
fn roles_select_the_local_and_name_ops() {
    assert_eq!(
        selected(|op| op.traits().has(Traits::LOCAL_BINDING_LOAD)),
        [Op::LoadLocal]
    );
    assert_eq!(
        selected(|op| op.traits().has(Traits::LOCAL_BINDING_STORE)),
        [Op::StoreLocal]
    );
    assert_eq!(
        selected(|op| op.traits().has(Traits::PLAIN_LOCAL_LOAD)),
        [Op::LoadLocalPlain]
    );
    assert_eq!(
        selected(|op| op.traits().has(Traits::PLAIN_LOCAL_STORE)),
        [Op::StoreLocalPlain]
    );
    assert_eq!(
        selected(|op| op.traits().has(Traits::FRAME_SLOT_READ)),
        [Op::LoadLocal, Op::ArgumentsLength, Op::ArgumentGet],
    );
    assert_eq!(
        selected(names_binding),
        [
            Op::LoadName,
            Op::LoadNameCall,
            Op::LoadNameTypeof,
            Op::ResolveName,
            Op::LoadResolvedName,
            Op::DeleteName,
            Op::StoreName,
            Op::StoreResolvedName,
        ],
    );
}

/// The arithmetic, literal and field roles select exactly the ops their emitters and matches
/// replaced.
#[test]
fn roles_select_the_arithmetic_and_literal_ops() {
    assert_eq!(
        selected(|op| op.traits().has(Traits::INCREMENT_UPDATE)),
        [Op::IncDec]
    );
    assert_eq!(
        selected(|op| op.traits().has(Traits::BINARY_RESULT)),
        [Op::Binary]
    );
    assert_eq!(
        selected(|op| op.traits().has(Traits::PAIR_LITERAL_MAKE)),
        [Op::MakeObject2]
    );
    assert_eq!(
        selected(|op| op.traits().has(Traits::WINDOW_LITERAL_MAKE)),
        [Op::MakeObjectLiteral]
    );
    assert_eq!(
        selected(|op| op.traits().has(Traits::NAMED_FIELD_WRITE)),
        [Op::SetField, Op::SetFieldStrict]
    );
}

/// The environment, constant and copy roles select exactly the ops their emitters and matches
/// replaced.
#[test]
fn roles_select_the_environment_constant_and_copy_ops() {
    assert_eq!(
        selected(|op| op.traits().has(ENVIRONMENT_REACHING)),
        [
            Op::CloneEnv,
            Op::LoadEnvLocal,
            Op::StoreEnvLocal,
            Op::MakeClosure
        ],
    );
    assert_eq!(
        selected(|op| op.traits().has(Traits::CONSTANT_LOAD)),
        [Op::LoadConst]
    );
    assert_eq!(selected(|op| op.traits().has(Traits::NO_OP)), [Op::Nop]);
    assert_eq!(
        selected(|op| op.traits().has(Traits::TDZ_INITIALIZE)),
        [Op::InitializeTdz]
    );
    assert_eq!(
        selected(|op| op.traits().has(Traits::REGISTER_COPY)),
        [Op::Move]
    );
}
