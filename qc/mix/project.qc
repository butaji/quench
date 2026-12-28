(use "core/run.qc")
(use "mix/mix.qc")
(use "print/print.qc")

(def (project interpreter program)
  (let (m (fn mix))
    (apply-one (apply-one (mix m m) interpreter) program)))

;; Only the machine code outlives the temporary functions.
(def (compile interpreter program)
  (let (mark (made) body (project interpreter program))
    (print-code body program) (link)
    (let (code (fn-code (fn body)))
      (forgotten mark)
      code)))
(def (forgotten mark)
  (rec clear (p (fn mark))
    (if (< p (fn (made))) (do (store8 p 0 0) (clear (+ p 8)))))
  (store8 (fn 0) 0 mark))
