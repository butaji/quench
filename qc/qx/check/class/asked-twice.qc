(define (size-of xs) (-> ((or sym (seq int))) int)
  (if (%eq? (%kind xs) (quote list)) (if (%null? xs) 0 (%car xs)) 1))
(size-of (%cons 1 (quote ())))
