(define (note t v) (%store (%load (%car (%cons (%load t 0) 0)) 0) 0 v))
(note (held-in (%alloc 1)) 5)
