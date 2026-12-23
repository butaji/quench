(define (gcd a b) (if (%eq a b) a (if (%lt a b) (gcd a (%sub b a)) (gcd (%sub a b) b))))
(gcd 1000003 97)
