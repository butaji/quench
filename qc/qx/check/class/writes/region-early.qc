(data (Holder state) (Holder (slot (block int))))
(define START (%alloc 1))
(define (alias h) (-> (Holder) Holder) h)
(%eq 7
  (let ((h (Holder START)))
    (let ((other (alias h)))
      (%store (%load other 0) 0 7))))
