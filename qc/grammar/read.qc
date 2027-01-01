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
(use "core/terms.qc")
(def (read-rule at v) val (in-turn (+ at 8) (behind-term at) v))
(def (in-turn at end v) val
  (if (= at end) (val 0)
    (let (x (term-read at v) next (behind-term at)) (if (= next end) x (in-turn next end v)))))
(def (term-read at v) val
  (let (w (load8 at 0))
    (case (term-kind w)
      TERM-SLOT (loadv (+ v (* 8 (term-number w))) 0)
      TERM-TOKEN (call need-token w)
      TERM-LIST (list-read (+ at 8) (behind-term at) v)
      TERM-FUNCTION (val (term-number w))
      (val (>>> w 4)))))
(def (list-read at end v) val
  (let (w (load8 at 0) next (+ at 8))
    (if (= (term-kind w) TERM-FUNCTION) (meant next end (term-number w) v)
      (case (term-number w)
        '=' (let (x (term-read (+ next 8) v)) (do (store8 (+ v (* 8 (term-number (load8 next 0)))) 0 x) x))
        'o' (ways-read next end v)
        'm' (if (begins? next v) (way-read next end v) (val 0))
        'a' (val (call any-passed))
        (do (call pass-end (load8 next 0) (int (term-read (+ next 8) v))) (val 0))))))
(def (ways-read at end v) val
  (if (= at end) (val 0)
    (if (begins? (+ at 8) v) (way-read (+ at 8) (behind-term at) v) (ways-read (behind-term at) end v))))
(def (asks at) (let (w (load8 at 0)) (if (= (term-kind w) TERM-LIST) (let (f (load8 at 8)) (if (= (term-kind f) TERM-FORM) (case (term-number f) ('s' 'w' 'i') (term-number f) 0) 0)) 0)))
(def (begins? at v)
  (let (w (load8 at 0))
    (if (= (term-kind w) TERM-TOKEN) (call comes? (term-number w))
      (case (asks at) 0 1 's' (sees-one (+ at 16) (behind-term at)) (int (term-read (+ at 16) v))))))
(def (way-read at end v) val
  (if (= (term-kind (load8 at 0)) TERM-TOKEN) (let (x (call pass-token (load8 at 0))) (if (= (+ at 8) end) (val x) (in-turn (+ at 8) end v)))
    (asks at) (in-turn (behind-term at) end v)
    (in-turn at end v)))
(def (sees-one at end) (if (= at end) 0 (or (call comes? (term-number (load8 at 0))) (sees-one (+ at 8) end))))
(def (meant a end f v) val
  (if (= a end) (val (call f))
    (let (x (term-read a v) b (behind-term a))
      (if (= b end) (val (call f x))
        (let (y (term-read b v) c (behind-term b))
          (if (= c end) (val (call f x y))
            (let (z (term-read c v) d (behind-term c))
              (if (= d end) (val (call f x y z))
                (let (u (term-read d v) e (behind-term d))
                  (if (= e end) (val (call f x y z u)) (val (call f x y z u (term-read e v)))))))))))))
