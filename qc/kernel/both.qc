(define (mix term division rows) (spec-with unwatched (bta term (heads division) rows) division))
(define (finished-again t) (%car (spec-owned unwatched (quote ()) (fn (st) (finish st (map (fn (d) (list (%car d) (cadr d) (caddr d) 0)) (units-in t)) (under-units t))))))
(define (spec-reversed ann division) (lined (spec-owned unwatched (ann-kinds ann) (fn (st) (spec-rounds st ann division 1)))))
(define (mix-extern term division rows) (spec-with unwatched (bta-extern term (heads division) rows) division))
