(define (count s n) (if (%lt (%byte-len s) 1) n (count (%slice s 1 (%byte-len s)) (%add n 1))))
(count (quote abc) 0)
