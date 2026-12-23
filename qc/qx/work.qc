(data ResidualCost (ResidualCost (work-count int) (test-count int)))
(define (residual-cost v) (-> (data) ResidualCost) (count-term v (ResidualCost 0 0)))
(define (count-terms xs bindings acc) (-> (data bool ResidualCost) ResidualCost)
  (cond ((not (%eq? (%kind xs) (quote list))) acc) ((%null? xs) acc)
        (else (count-terms (%cdr xs) bindings
                (count-term (if bindings (kid (%car xs) 1) (%car xs)) acc)))))
(define (count-term v acc) (-> (data ResidualCost) ResidualCost)
  (cond ((not (%eq? (%kind v) (quote list))) acc) ((%null? v) acc)
        (else
          (let ((h (%car v)))
            (cond ((%eq? h (quote quote)) acc)
                  ((%eq? h (quote let)) (count-term (kid v 2) (count-terms (kid v 1) #t acc)))
                  (else
                    (match acc ((ResidualCost w t)
                      (let ((next (ResidualCost (+ w 1) (if (%eq? h (quote if)) (+ t 1) t))))
                        (if (%eq? h (quote fn)) (count-term (kid v 2) next) (count-terms v #f next)))))))))))
(define (box-kind h) (-> (data) sym)
  (case h ((%kind %kindeq %eq? %null? %ptr?) (quote test)) ((%alloc %cons) (quote box)) ((%load %store %car %cdr) (quote unbox)) (else (quote none))))
