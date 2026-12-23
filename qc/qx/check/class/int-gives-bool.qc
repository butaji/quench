(sig wrong (-> (int) int))
(define (wrong n) (if (%eq n 0) #t (wrong (%sub n 1))))
(wrong 2)
