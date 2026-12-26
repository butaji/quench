(let ((js-start
        (begin
          (heap-saved!)
          (let ((whole (fn (src path goal) (js-parser-fn src "unit" goal))))
            (node-booted (js-ready whole) (fn () (wasm-engine-fn (quote ()))) whole)))))
  (begin
    (heap-packed
      (fn ()
        (let ((p (linked-program)) (names (kept-names)))
          (if (%null? p)
            (if (pair? names)
              (let ((r
                      (js-run-with js-start (run-program js-start)
                        (fn () (begin (host-ask (quote keep) (%cdr names)) (quote ()))))))
                (begin (heap-packed (heap-held)) (heap-held)))
              (let ((q (cut-asked)))
                (if (%null? q)
                  (ran
                    (asked
                      (fn (policy args)
                        (node-main (engine-in js-start (fn () (wasm-engine-fn (heat-by policy "+")))) js-parser-fn
                          (if (%null? policy) policy (hot-heat policy))))))
                  (cut-ready q no-needs))))
            (run-linked p)))))
    (heap-held)))
