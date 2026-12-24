(define (wasm-args parse)
  (fn (policy argv) (in-file argv "FILE.wasm [EXPORT [ARGS...]]" (fn (file src more) (wasm-run (parse src file (quote module)) more)))))
(let ((wasm-parse wasm-parser-fn)) (fn (start) (run-main (wasm-args wasm-parse))))
