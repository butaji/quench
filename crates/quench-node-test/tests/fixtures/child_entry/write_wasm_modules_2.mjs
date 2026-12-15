(module (import "./lib.wasm" "g" (global i32)) (import "./lib.wasm" "add" (func $add (param i32 i32) (result i32)))
        (import "./host.mjs" "log" (func $log (param i32)))
        (func (export "start") global.get 0 i32.const 1 call $add call $log) (start 2))