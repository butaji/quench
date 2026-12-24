(data (Kinds bare) (IsKinds (any (or (sealed row-kinds int) (sealed outside int)))))
(define (outside from) (-> (sym) Kinds) (case from ((input field) 127) (else (%exit 1))))
(define (row-kinds h) (-> (sym) Kinds) (if (%eq? h (quote %car)) 64 1))
(define (shown ks) (-> (Kinds) int) (%and ks 1))
