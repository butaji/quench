;; GRAMMAR: what the terms of a rule do when a text is read. This is the one definition of it: mix makes the parser of a language from it and the rules.
;; The terms go in turn, and the last one gives the value.
;;   "word"              this token has to come, and is passed. A class as "<name>" gives the token's value.
;;   (= slot term)       keeps a value
;;   (function term ..)  another rule, or what has been read so far means this. A rule that is given to a function is read by it, here.
;;   (or (term ..) ..)   the first way that can begin here: with its token, with one of (sees "word" ..), when (when term) or (if term) is true, or with
;;                       anything else. `when` asks for what stands in the text, `if` for what the reader knows: ways-read that differ by `if` read the same.
;;   (maybe term ..)     one way or none
;;   (any)               passes the token that is there, and gives its number
;;   (closes "word" line)  passes the token that ends what began in this line
;; A rule by `letters` reads no tokens but what they are made of: there a text is the letters that come next.
(use "core/terms.qc")
(def (read-rule at v by) val (in-turn (+ at 8) (behind-term at) v by))
(def (in-turn at end v by) val
  (if (= at end) (val 0)
    (let (x (term-read at v by) next (behind-term at)) (if (= next end) x (in-turn next end v by)))))
(def (term-read at v by) val
  (let (w (load8 at 0))
    (case (term-kind w)
      TERM-SLOT (loadv (+ v (* 8 (term-number w))) 0)
      TERM-TOKEN (if by (if (spelled? w) (gone-past w by) (val (no-digit))) (call need-token w))
      TERM-LIST (list-read (+ at 8) (behind-term at) v by)
      TERM-FUNCTION (val (term-number w))
      (val (>>> w 4)))))
(def (list-read at end v by) val
  (let (w (load8 at 0) next (+ at 8))
    (if (= (term-kind w) TERM-FUNCTION) (meant next end (term-number w) v by)
      (case (term-number w)
        '=' (let (x (term-read (+ next 8) v by)) (do (store8 (+ v (* 8 (term-number (load8 next 0)))) 0 x) x))
        'o' (ways-read next end v by)
        'm' (if (begins? next v by) (way-read next end v by) (val 0))
        'a' (val (if by (letter-passed) (call any-passed)))
        (do (call pass-end (load8 next 0) (int (term-read (+ next 8) v by))) (val 0))))))
(def (ways-read at end v by) val
  (if (= at end) (val 0)
    (if (begins? (+ at 8) v by) (way-read (+ at 8) (behind-term at) v by) (ways-read (behind-term at) end v by))))
(def (asks at) (let (w (load8 at 0)) (if (= (term-kind w) TERM-LIST) (let (f (load8 at 8)) (if (= (term-kind f) TERM-FORM) (case (term-number f) ('s' 'w' 'i') (term-number f) 0) 0)) 0)))
(def (begins? at v by)
  (let (w (load8 at 0))
    (if (= (term-kind w) TERM-TOKEN) (here? w by)
      (case (asks at) 0 1 's' (sees-one (+ at 16) (behind-term at) by) (int (term-read (+ at 16) v by))))))
(def (way-read at end v by) val
  (if (= (term-kind (load8 at 0)) TERM-TOKEN) (let (x (gone-past (load8 at 0) by)) (if (= (+ at 8) end) (val x) (in-turn (+ at 8) end v by)))
    (asks at) (in-turn (behind-term at) end v by)
    (in-turn at end v by)))
(def (sees-one at end by) (if (= at end) 0 (or (here? (load8 at 0) by) (sees-one (+ at 8) end by))))
(def (here? w by) (if by (spelled? w) (call comes? (term-number w))))
(def (gone-past w by) val (if by (do (skip (load8 (term-place w) 0)) (val 0)) (call pass-token w)))
(def (spelled? w) (let (t (term-place w)) (and (<= (+ (g POS) (load8 t 0)) (g END)) (same-letters (g POS) (+ t 8) (load8 t 0)))))
(def (letter-passed) (let (c (peek 0)) (do (skip 1) c)))
;; Who prints a program hears what its rules call (HEARS, grammar/say.qc). Nobody else does.
(def (told-of f (x val)) (if HEARS (phrase-heard f x) 0))
(def (meant a end f v by) val
  (if (= a end) (do (told-of f (val 1)) (val (call f)))
    (let (x (term-read a v by) b (behind-term a))
      (if (= b end) (do (told-of f x) (val (call f x)))
        (let (y (term-read b v by) c (behind-term b))
          (if (= c end) (do (told-of f x) (val (call f x y)))
            (let (z (term-read c v by) d (behind-term c))
              (if (= d end) (do (told-of f x) (val (call f x y z)))
                (let (u (term-read d v by) e (behind-term d))
                  (if (= e end) (do (told-of f x) (val (call f x y z u))) (let (w (term-read e v by)) (do (told-of f x) (val (call f x y z u w))))))))))))))
