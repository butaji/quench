(data (Vec (made make)) (Vec (rest items int)))
(define (make n) (-> (int) (new Vec))
  (let ((v (%alloc n))) (begin (let fill ((i n)) (if (%lt 0 i) (begin (%store v (%sub i 1) 7) (fill (%sub i 1))) 0)) v)))
(%store (make 1) 1 8)
