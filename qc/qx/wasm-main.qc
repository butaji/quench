(define (wasm-args parse argv)
  (in-file argv "FILE.wasm [EXPORT [ARGS...]]" (fn (file src more) (wasm-run (parse src file (quote module)) more))))
(let ((wasm-parse wasm-parser-fn)) (let ((go (fn (policy args) (wasm-args wasm-parse args)))) (fn (start) (run-main go))))
