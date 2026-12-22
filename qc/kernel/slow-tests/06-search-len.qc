(define (len xs) (if (%null? xs) 0 (%add 1 (len (%cdr xs)))))
(define (scale-by-len xs ys acc)
  (if (%null? xs) acc (scale-by-len (%cdr xs) ys (%cons (%add (len ys) (%car xs)) acc))))
(scale-by-len (quote (1 2)) (quote (a b c)) (quote ()))
