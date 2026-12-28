(use "core/run.qc")
(use "mix/mix.qc")
(use "print/print.qc")

(def (project interpreter program)
  (let (m (fn mix))
    (apply-one (apply-one (mix m m) interpreter) program)))

;; Only the machine code outlives the temporary functions.
(def (compile interpreter program)
  (let (mark (made) body (project interpreter program) open (function))
    (forms-opened body (fn open))
    (print-code open program) (link)
    (let (code (fn-code (fn open)))
      (forgotten mark)
      code)))
(def (forgotten mark)
  (clear-bytes (fn mark) (- (fn (made)) (fn mark)))
  (store8 (fn 0) 0 mark))
