(let ((node-start (node-booted (js-ready js-parser-fn) js-parser-fn))) (begin (heap-seal!) (fn (start) (ran (node-main node-start js-parser-fn)))))
