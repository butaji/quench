(define (value-join run rest) (fn (env) (let ((r (run env))) (if (%eq? r NORMAL) (rest env) (returned r)))))
(define (value-of run) (fn (env) (returned (run env))))
(define (way-if yes no split last on mixed)
  (cond
    ((%eq? yes (quote off)) (split (last #t) (on #f)))
    ((%eq? no (quote off)) (split (on #t) (last #f)))
    (else (mixed))))
