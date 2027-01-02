;; EXAMPLES. Code that is made while the program runs is made for values that are there at this moment. So a register has an example: what it would hold now.
;; That of an argument is given, that of a load is read at once, all else is worked out from how it was made. An example proves nothing: it only says which
;; way is worth its rows.
(given EXAMPLES 8)           ; says whether a word at an address can be read now; 0 where nothing runs
(given GIVEN-EXAMPLES 64)    ; of the arguments, 0: none
(room EXAMPLE-OF (* 65536 8))    ; 0: not worked out yet
(given LAST-HELD 8)              ; says what the register behind an offset in the outmost frame held when it was written the last time, or 0
(room OUTMOST-SLOTS 8)
(def (example-at r) (+ EXAMPLE-OF (<< r 3)))
(def NO-EXAMPLE LOWEST)
(def (example-one-of x y op)
  (if (and (!= x NO-EXAMPLE) (!= y NO-EXAMPLE)) (if (gives? op x y) (calc op x y) NO-EXAMPLE)
    NO-EXAMPLE))
;; An element that nobody knows is as good as the first: A is where the list is, or A is how far from it, and nobody knows X.
(def (example-first a x) (let (z (+ a (max 0 (lo x)))) (if (and (!= a NO-EXAMPLE) (call (load8 EXAMPLES 0) (& z -8))) z NO-EXAMPLE)))
(def (example-sum a b)
  (let (x (example a) y (example b)) (if (= x NO-EXAMPLE) (example-first y a) (= y NO-EXAMPLE) (example-first x b) (+ x y))))
(closed (example r)
  (let (op (made-op r) seen (load8 (example-at r) 0))
    (if (known r) (lo r) seen seen
      (let (v (if (or (= op 1) (= op 54)) (example (made-a r)) (one op) (example-one-of (example (made-a r)) 0 op)
                (= op 24) (example-sum (made-a r) (made-b r)) (two op) (example-one-of (example (made-a r)) (example (made-b r)) op) (= op FORMED) (example-by (made-b r) (made-a r))
                (and (>= op FIRST-OWN) (!= op NONE) (= (fn-params (fn op)) 1)) (example-by op (made-a r)) NO-EXAMPLE))
        (do (store8 (example-at r) 0 v) v)))))
;; A form and what it was made of stand for each other by functions of the language.
(def (example-by g x)
  (let (e (example x) y (if (= e NO-EXAMPLE) 0 (applied g (const e (kind x))))) (if (and y (known (- y 1))) (lo (- y 1)) NO-EXAMPLE)))
;; Register r gets the example of x, if it has none.
(def (example-from r x) (if (and (load8 EXAMPLES 0) (let (e (load8 (example-at r) 0)) (or (not e) (= e NO-EXAMPLE)))) (store8 (example-at r) 0 (example x))))
(def (example-read r op x at)
  (if (load8 EXAMPLES 0)
    (let (p (+ (if (= x NONE) 0 (example x)) at)) (store8 (example-at r) 0 (if (call (load8 EXAMPLES 0) p) (loaded p op) NO-EXAMPLE)))))
;; What no example is known of, as the answer of a call: the run has had one of it in the round before, in the register that gets it now.
(def (example-held r slots at)
  (if (and (load8 LAST-HELD 0) (= slots (load8 OUTMOST-SLOTS 0)) (= (example r) NO-EXAMPLE))
    (let (e (call (load8 LAST-HELD 0) at)) (if e (store8 (example-at r) 0 e)))))
;; Is this a way that the examples don't take? What such a one brings to where ways meet is an example only as long as no other brings one.
(room ELSEWHERE-SHOWN 8)
(def (off-example c yes)
  (if (and (load8 EXAMPLES 0) (not (load8 ELSEWHERE-SHOWN 0))) (let (e (example c)) (if (and (!= e NO-EXAMPLE) (!= (!= e 0) yes)) (note! ELSEWHERE-SHOWN 1)))))
(def (example-brought j x)
  (if (or (not (load8 EXAMPLES 0)) (load8 ELSEWHERE-SHOWN 0)) (example-from j x)
    (let (e (example x)) (if (!= e NO-EXAMPLE) (store8 (example-at j) 0 e)))))
