(define (compare-masked a b) (list (%lt a (%and b 255)) (%le a (%and b 65535)) (%eq a (%and b 4294967295))))
(list (compare-masked -1 0) (compare-masked 255 -1) (compare-masked 65535 -1) (compare-masked 4294967295 -1)
  (compare-masked 4294967296 4294967296))
