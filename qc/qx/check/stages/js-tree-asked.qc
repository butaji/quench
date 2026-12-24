(define (cx-chain e sc)
  (let ((x (cx-ch (kid e 1) sc)))
    (fn (env) (let ((v (x env))) (if (%eq? (tag (if (%eq? v SHORT) e (kid e 1))) (quote Chain)) (quote ()) v)))))
