(assert_malformed (module binary "") "unexpected end")
(assert_invalid
  (module (func (unreachable) (drop (local.get 0))))
  "unknown local")
(module (func (export "answer") (result i32) i32.const 42))
(assert_return (invoke "answer") (i32.const 42))
(invoke "answer")
