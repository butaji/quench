(define (smoke-laws)
  (let ((rs (run-all (list (list (qx) (quote prof) (quote qc/qx/check/prof/sum.lua))
                           (list (qx) (quote check) (quote test262) (quote built-ins/Array/prototype/map/length.js))))))
    (list (smoke (quote prof-runs) (nth rs 0) (quote " instructions; lua5.4 ") 3)
          (smoke (quote test262-runs) (nth rs 1) (quote "test262: 1 / 1 passed") 2))))
(define (smoke name r needle at)
  (list name (if (if (= (nth r 0) 0) (has-text? needle (nth r at)) #f) #t
                 (cat (list (quote "printed ") (shorten (nth r 2)) (quote " ") (shorten (nth r 3)))))))
