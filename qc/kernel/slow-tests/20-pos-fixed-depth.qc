(define (nth i xs) (if (%null? xs) 0 (if (%eq? i 0) (%car xs) (nth (%sub i 1) (%cdr xs)))))
(define (seconds-of xss acc)
  (if (%null? xss) acc (seconds-of (%cdr xss) (%cons (nth 1 (%car xss)) acc))))
(seconds-of (quote ((1 2) (3 4))) (quote ()))
