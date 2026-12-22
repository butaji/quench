(define (rev-into xs acc) (if (%null? xs) acc (rev-into (%cdr xs) (%cons (%car xs) acc))))
(define (squares-of xs acc)
  (if (%null? xs) (rev-into acc (quote ())) (squares-of (%cdr xs) (%cons (%mul (%car xs) (%car xs)) acc))))
(squares-of (quote (1 2 3)) (quote ()))
