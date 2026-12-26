(let ((js-start
        (begin
          (heap-saved!)
          (let ((whole (fn (src path goal) (js-parser-fn src "unit" goal))))
            (node-booted (js-ready whole) (fn () (wasm-engine-fn (quote ()))) whole)))))
  (let ((go
          (fn (policy args)
            (node-main (engine-in js-start (fn () (wasm-engine-fn (heat-by policy "+")))) js-parser-fn
              (if (%null? policy) policy (hot-heat policy))))))
    (begin (heap-packed (fn () (run-main go))) (heap-held))))
