; => 10
(define i 0)
(define total 0)
(while (< i 10)
  (set! total (+ total 1))
  (set! i (+ i 1)))
total
