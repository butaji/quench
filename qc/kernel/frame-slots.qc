(define (env-get e i) (%load e (%add F-SLOTS i)))
(define (env-put e i v) (changes e) (begin (%store e (%add F-SLOTS i) v) v))
