(define (float-mod x y) (-> (float float) float)
  (let ((m (%frem x y))) (if (if (%flt 0.0 m) (%flt y 0.0) (if (%flt m 0.0) (%flt 0.0 y) #f)) (%fadd m y) m)))
