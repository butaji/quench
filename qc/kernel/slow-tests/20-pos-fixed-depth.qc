(define (nth xs i) (if (%null? xs) 0 (if (%eq? i 0) (%car xs) (nth (%cdr xs) (%sub i 1)))))
(define (seconds-of xss acc)
  (if (%null? xss) acc (seconds-of (%cdr xss) (%cons (nth (%car xss) 1) acc))))
(seconds-of (quote ((1 2) (3 4))) (quote ()))
