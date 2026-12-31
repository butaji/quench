;; EXAMPLES. Code that is made while the program runs is made for values that are there at this moment. So a register has an example: what it would hold now.
;; That of an argument is given, that of a load is read at once, all else is worked out from how it was made. An example proves nothing: it only says which
;; way is worth its rows.
(room EXAMPLES 8)           ; says whether a word at an address can be read now; 0 where nothing runs
(room GIVEN-EXAMPLES 64)    ; of the arguments, 0: none
(room EXAMPLE-OF (* 65536 8))    ; 0: not worked out yet
(def (example-at r) (+ EXAMPLE-OF (<< r 3)))
(def NO-EXAMPLE LOWEST)
(def (example-one-of x y op)
  (if (and (!= x NO-EXAMPLE) (!= y NO-EXAMPLE)) (if (gives? op x y) (calc op x y) NO-EXAMPLE)
    (!= op 24) NO-EXAMPLE
    (let (z (if (= x NO-EXAMPLE) y x)) (if (call (load8 EXAMPLES 0) (& z -8)) z NO-EXAMPLE))))   ; an element that nobody knows is as good as the first
(closed (example r)
  (let (op (made-op r) seen (load8 (example-at r) 0))
    (if (known r) (lo r) seen seen
      (let (v (if (or (= op 1) (= op 54)) (example (made-a r)) (one op) (example-one-of (example (made-a r)) 0 op)
                (two op) (example-one-of (example (made-a r)) (example (made-b r)) op) NO-EXAMPLE))
        (do (store8 (example-at r) 0 v) v)))))
;; Register r gets the example of x, if it has none.
(def (example-from r x) (if (and (load8 EXAMPLES 0) (not (load8 (example-at r) 0))) (store8 (example-at r) 0 (example x))))
(def (example-read r op x at)
  (if (load8 EXAMPLES 0)
    (let (p (+ (if (= x NONE) 0 (example x)) at)) (store8 (example-at r) 0 (if (or (= x NONE) (call (load8 EXAMPLES 0) p)) (loaded p op) NO-EXAMPLE)))))
