//! A private record can carry one varying field through its original register.
use super::{Effect, project};

fn scalar_payload(args: &str, extra: &str) -> bool {
    let bodies = project(&format!(
        "local function make(x,y,z) local p={{x=x,y=y,z=z}} return p end
         for i=1,100 do
            local p=make({args})
            {extra}
            print(p.x ~ p.y ~ p.z)
         end"
    ));
    let body = bodies[1].as_ref().unwrap();
    matches!(body.before[0].as_ref().unwrap().effect, Some(Effect::Alias(_)))
}

#[test]
fn payload_may_move_among_constant_fields() {
    for args in ["i,4,0", "4,i,0", "4,0,i"] {
        assert!(scalar_payload(args, ""), "{args}");
    }
}

#[test]
fn payload_requires_one_word_and_no_other_observers() {
    assert!(!scalar_payload("i,i+1,0", ""));
    assert!(!scalar_payload("i,4,0", "local q=p q.y=i"));
    assert!(!scalar_payload("i,4,0", "print(p == make(i,4,0))"));
}
