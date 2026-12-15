//! Regressions for compile-time scope facts (class environment clones, long chains) and the
//! direct-eval cache's caller identity.

use super::subset_tests::output;
use quench_runtime::Engine;

#[test]
fn class_clones_environment_only_inside_loops() {
    // A class evaluated once per activation shares the scope; one in a loop gets a copy per
    // evaluation so its methods keep that iteration's bindings.
    let source = r#"
class Once { static v = 1; m() { return Once.v; } }
const kept = [];
for (let i = 0; i < 3; i++) { class K { static v = i; get() { return K; } } kept.push(K); }
print([new Once().m(), kept.map((k) => k.v + ":" + (new k().get() === k)).join()].join("|"));
"#;
    let program = Engine::specialize(source, "class-clone.js").unwrap();
    program.compile_released();
    let clones = program.functions[0]
        .instructions()
        .filter(|instruction| instruction.op() == quench_runtime::bytecode::Op::CloneEnv)
        .count();
    assert!(clones >= 1);
    program.validate().unwrap();
    assert_eq!(output(source), ["1|0:true,1:true,2:true"]);
}

