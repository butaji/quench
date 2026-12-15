//! The receiver must stay private until the constructor establishes each field.
mod common;

use common::{returns_number, solved_from_script};

#[test]
fn detached_work_preserves_a_fresh_receiver() {
    let source = "function C() { this.n = 4; const f = (function(){return function(){return 3}})();
        const a = new Uint32Array(this.n); for(let i=0;i<a.length;i++) a[i]=f();
        this.v = 7; } function run(){return new C().v} run();";
    returns_number(solved_from_script(source, "run"), "run", 7);
}

#[test]
fn a_late_store_cannot_cover_an_earlier_observation() {
    for body in [
        "if (k) return;",
        "while (k) { this.v = 7; break; } return;",
        "const before = this.v;",
        "const read = () => this.v; read();",
        "observe(this);",
        "try { if(k) throw 1; } catch(e) { return; }",
        "eval('this.v');",
    ] {
        let source = format!(
            "function observe(o){{return o.v}} function C(k){{ {body} this.v=7; }}
            function run(k){{return new C(k).v}} run(true); run(false);"
        );
        let returned = solved_from_script(&source, "run").returned;
        assert!(
            !returned
                .ty
                .is_subtype(quench_runtime::typed_ir::Type::NUMBER),
            "{body} returned {returned:?}"
        );
    }
}
