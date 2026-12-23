(data ResidualCost (ResidualCost (work-count int) (test-count int)))
(sig residual-cost (-> (data) ResidualCost))
(define (residual-cost v) (count-term v (ResidualCost 0 0)))
(sig count-terms (-> (data bool ResidualCost) ResidualCost))
(define (count-terms xs bindings acc)
  (cond ((not (%eq? (%kind xs) (quote list))) acc) ((%null? xs) acc)
        (else (count-terms (%cdr xs) bindings
                (count-term (if bindings (kid (%car xs) 1) (%car xs)) acc)))))
(sig count-term (-> (data ResidualCost) ResidualCost))
(define (count-term v acc)
  (cond ((not (%eq? (%kind v) (quote list))) acc) ((%null? v) acc)
        (else
          (let ((h (%car v)))
            (cond ((%eq? h (quote quote)) acc)
                  ((%eq? h (quote let)) (count-term (kid v 2) (count-terms (kid v 1) #t acc)))
                  (else
                    (match acc ((ResidualCost w t)
                      (let ((next (ResidualCost (+ w 1) (if (%eq? h (quote if)) (+ t 1) t))))
                        (if (%eq? h (quote fn)) (count-term (kid v 2) next) (count-terms v #f next)))))))))))
