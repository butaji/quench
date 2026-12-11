use crate::Engine;
use crate::test_host::TestHost;
use crate::vm::Vm;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn json_stringify_plans_kept_between_calls_follow_prototype_changes() {
    // The writer keeps its (shape, prototype) plans between calls; a prototype that gains or
    // loses `toJSON` afterwards, on any link of the chain, changes the next call's result.
    let source = r#"
const out = [];
class P { constructor() { this.a = 1; this.b = [2]; } }
const p = new P(), q = { c: p };
out.push(JSON.stringify(q), JSON.stringify(q));
P.prototype.toJSON = function () { return 'P'; }; out.push(JSON.stringify(q));
delete P.prototype.toJSON; out.push(JSON.stringify(q));
Object.prototype.toJSON = function () { return 'O'; }; out.push(JSON.stringify(q)); delete Object.prototype.toJSON;
out.push(JSON.stringify([q, [1]]));
Array.prototype.toJSON = function () { return 'A'; }; out.push(JSON.stringify([q, [1]])); delete Array.prototype.toJSON;
p.toJSON = () => 'own'; out.push(JSON.stringify(q)); delete p.toJSON; out.push(JSON.stringify(q));
Object.setPrototypeOf(p, { toJSON() { return 'swapped'; } }); out.push(JSON.stringify(q));
print(JSON.stringify(out));
"#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "json_stringify_plans_kept_between_calls.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            r#"["{\"c\":{\"a\":1,\"b\":[2]}}","{\"c\":{\"a\":1,\"b\":[2]}}","{\"c\":\"P\"}","{\"c\":{\"a\":1,\"b\":[2]}}","\"O\"","[{\"c\":{\"a\":1,\"b\":[2]}},[1]]","\"A\"","{\"c\":\"own\"}","{\"c\":{\"a\":1,\"b\":[2]}}","{\"c\":\"swapped\"}"]"#
        ]
    );
}
