(define (nth xs i) (cond ((%null? xs) 0) ((%eq? i 0) (%car xs)) (else (nth (%cdr xs) (%sub i 1)))))
(define (seconds-of xss acc)
  (if (%null? xss) acc (seconds-of (%cdr xss) (%cons (nth (%car xss) 1) acc))))
(seconds-of (quote ((1 2) (3 4))) (quote ()))
