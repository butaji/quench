(define (prof-laws)
  (let ((r (%car (run-all (list (list (qx) (quote prof) (quote qc/qx/check/prof/sum.lua)))))))
    (list (list (quote prof-runs)
                (if (if (= (nth r 0) 0) (has-text? (quote " instructions; lua5.4 ") (nth r 3)) #f) #t
                    (cat (list (quote "qx prof printed ") (shorten (nth r 3)) (shorten (nth r 2)))))))))
