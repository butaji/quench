(define (cell-code v) `(quote ,(let ((r (%alloc 1))) (begin (%store r 0 v) r))))
(cell-code 1)
