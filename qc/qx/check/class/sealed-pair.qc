(after openings/sealed.qc)
(define (by-hand kind n) (-> (sym int) Fact) (list kind n))
(kind-in (by-hand (quote int) 1))
