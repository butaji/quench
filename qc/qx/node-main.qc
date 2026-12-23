(let ((node-start (node-booted (js-ready js-parser-fn) (fn () (wasm-engine-fn (quote ()) (quote ()))) js-parser-fn))) (fn (start) (ran (node-main node-start js-parser-fn))))
