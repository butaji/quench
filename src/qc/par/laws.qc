; par-laws.qc: the inputs and the mapped functions of par-map's laws. An input is a list of small
; naturals drawn by gen.qc's generator; each function is pure, and one fails on some items, so the
; laws see results of every data kind and the first failure's error.

(define INPUT-MAX 9)
(define ITEM-RANGE 20)
(define FAIL-EVERY 7)
(define FAIL-AT 3)

; COUNT naturals below ITEM-RANGE after the items of ACC, from seed S: (list seed').
(define (naturals count s acc)
  (if (= count 0) (made acc s)
      (let ((g (rng s ITEM-RANGE))) (naturals (- count 1) (seed g) (conj acc (val g))))))
; Input K of the case set named by seed S: up to INPUT-MAX items.
(define (law-input k s)
  (let ((g (rng (+ s k) (+ INPUT-MAX 1)))) (val (naturals (val g) (seed g) (list)))))

(define (law-square x) (* x x))
(define (law-fib n) (if (< n 2) n (+ (law-fib (- n 1)) (law-fib (- n 2)))))
(define (law-shape x) (list x (* x 0.5) "item" (list (= (% x 2) 0) (law-fib x))))
(define (law-fails x) (if (= (% x FAIL-EVERY) FAIL-AT) (fail (list "failed" x)) (law-square x)))
