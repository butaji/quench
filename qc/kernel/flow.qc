(define (flow-either a b) (-> (sym sym) sym) (if (%eq? a b) a (quote some)))
(define (flow-seq ss so)
  (if (%null? ss)
    so
    (let ((f (flow (%car ss))))
      (cond ((%eq? f (quote off)) f) ((%eq? f (quote on)) (flow-seq (%cdr ss) so)) (else (flow-seq (%cdr ss) f))))))
