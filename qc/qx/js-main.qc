(define (js-args ready policy parse engine argv)
  (if (packed?) (js-packed ready policy parse engine argv)
      (in-file argv "FILE.js|FILE.ts [module]"
        (fn (file src more)
          (let ((made (goal-tree parse src file (if (if (module-file? file) #t (if (%null? more) #f (%eq? (%car more) (quote module)))) (quote module) (quote script)))))
            (if (failed-tree? (%cdr made)) (%cons (quote error) (%symcat "Uncaught SyntaxError: " (%sys-text (%cdr (%cdr made)))))
                (js-started ready policy parse engine made file)))))))
(define (js-started ready policy parse engine made file)
  (js-run-p (engine-in ready (fn () (engine (heat-by policy "+")))) (heat-by policy "") parse (%cdr made) file (%car made)))
(define ASKS-NODE ".node")
(define (js-packed ready policy parse engine argv)
  (let* ((file (if (pair? argv) (%car argv) "-")) (src (if (%eq (%symbyte file 0) 45) (quote ()) (%sys-read file))))
    (if (if (%null? src) #t (if (says-node? src) #t (node-told?))) ASKS-NODE
        (let ((made (goal-tree parse src file (if (module-file? file) (quote module) (quote script)))))
          (if (if (failed-tree? (%cdr made)) #t (needs-node? (body-of (%cdr made)))) ASKS-NODE (js-started ready policy parse engine made file))))))
(define (says-node? src) (-> (sym) truth) (any? (fn (w) (%le 0 (%find src w 0))) (quote ("require(" "module.exports" "import(" "Buffer" "process.exit" "process.on"))))
(define (node-told?) (-> () truth)
  (let ((given (%sys-env "NODE_OPTIONS")))
    (if (if (%null? given) #f (any? (fn (w) (not (if (%eq? w "") #t (if (starts? "--max-old-space-size=" w) #t (%eq? w "--use-openssl-ca"))))) (tsplit given " "))) #t
        (any? (fn (n) (not (%null? (%sys-env n)))) (quote ("QUENCH_WORKER_FD" "QUENCH_MISSING" "NODE_V8_COVERAGE"))))))

(let ((js-start (js-ready js-parser-fn)) (js-engine wasm-engine-fn)) (let ((go (fn (policy args) (js-args js-start policy js-parser-fn js-engine args)))) (fn (start) (run-main go))))
