//! Reusing a reaching definition does not discard later observations.
use super::{Effect, effects, project};
use quench_runtime::staged::abstract_frame::Access;

#[test]
fn boolean_forwarding_preserves_independent_observers() {
    for key in [".active", "[1]"] {
        for observer in ["", "t", "alias"] {
            let extra = if observer.is_empty() {
                String::new()
            } else {
                format!("if {observer}{key} then print(i) end")
            };
            let bodies = project(&format!(
                "local t={{}} local alias=t
                 for i=1,(arg[1] and 17 or 3) do
                     t{key}=i<8
                     if t{key} then print(i) end
                     {extra}
                 end"
            ));
            let body = bodies[0].as_ref().unwrap();
            let kept = effects(body).any(|row| {
                matches!(row, Effect::Field { access: Access::Store(_), .. })
            });
            assert_eq!(kept, !observer.is_empty(), "{key} / {observer}");
            assert!(effects(body).any(|row| matches!(row, Effect::Alias(_))), "{key}");
        }
    }
}
