(define (env-out e) (-> (Frame) Outer) (%load e F-UP))
(define (env-get e i) (-> (Frame int) Value) (%load e (%add F-SLOTS i)))
(define (env-put e i v) (-> (Frame int Value) Value) (changes e) (begin (%store e (%add F-SLOTS i) v) v))
