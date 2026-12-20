; => 20
(let ((a 1))
  (begin (set! a (+ a 1)) (set! a (* a 10)) a))
