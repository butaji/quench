(data (Holder state) (Holder (slot (block int))))
(define START (%alloc 1))
(define (alias h) (-> (Holder) Holder) h)
(%eq 7
  (let ((h (Holder (%alloc 1))))
    (let ((other (alias h)))
      (begin (%store h 0 START) (%store (%load other 0) 0 7)))))
