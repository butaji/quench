(define (slot env i) (%load env (%add F-SLOTS i)))
(define (frame-put env i v) (changes env) (%store env (%add F-SLOTS i) v))
