(define (cs-then how run rest) (case how ((on) (cs-on run rest)) ((off) run) (else (cs-seq run rest))))
(define (flow-either a b) (-> (sym sym) sym) (if (%eq? a b) a (quote some)))
(define (flow-seq ss so)
  (if (%null? ss) so
      (let ((f (flow (%car ss)))) (cond ((%eq? f (quote off)) f) ((%eq? f (quote on)) (flow-seq (%cdr ss) so)) (else (flow-seq (%cdr ss) f))))))
(define (labeled b l) (fn (env) (let ((r (b env))) (if (if (pair? r) (if (%eq? (%car r) BRK) (%eq? (%cdr r) l) #f) #f) NORMAL r))))
