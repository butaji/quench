(after openings/proof.qc)
(define (moved op p) (-> (sym Proof) Proof) (%cons op (%cdr p)))
(head-of (made (moved (quote same) (proven (quote not) 1))))
