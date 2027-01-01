;; THE LIBRARY'S TABLE FUNCTIONS. They read and write as the program does, so metatables count; a plain list in the middle of itself is the usual case.
(use "lua/lib.qc")
(closed (get-at (t val) i) val (lua-index t (int-val i)))
(closed (put-at (t val) i (v val)) (do (lua-set-index t (int-val i) v) 0))
(def (length-of (t val)) (let (n (lua-len t)) (if (int? n) (int-of n) (let (w (whole-of (as-number n))) (if (= w 0) (int (fails "object length is not an integer")) (int-of w))))))
;; Any value whose metatable has what is asked for can stand for a table.
(def (need-list i name (v val)) val (if (or (table? v) (!= (meta v) 0)) v (bad-argument i name v "table")))
(def (plain-list? (t val)) (and (table? t) (no-meta? t)))

(apart (lib-insert (f val) (l val)) val
  (let (many (list-count l) t (need-list 1 "insert" (lua-pick l 0)))
    (do
      (if (= many 2)
        (let (v (list-at l 1))
          (if (and (!= v 0) (plain-list? t)) (list-push t v) (put-at t (+ (length-of t) 1) v)))
        (!= many 3) (int (fails "wrong number of arguments to 'insert'"))
        (let (end (+ (length-of t) 1) i (need-int 2 "insert" (list-at l 1)))
          (if (u< (- i 1) end)
              (do (if (< i end) (do (put-at t end (get-at t (- end 1))) (moved-up t i (- end 1) (+ i 1)))) (put-at t i (list-at l 2)))
            (int (wrong-argument 2 "insert" (str-text "position out of bounds"))))))
      (lua-nothing))))
;; What stands at from .. end-1 goes to the places from `to` on, the last one first.
(def (moved-up (t val) from end to)
  (if (and (plain-list? t) (<= end (count-of t))) (copy-back (+ (int (list-of t)) 8 (<< from 3)) (+ (int (list-of t)) 8 (<< to 3)) (- end from))
    (rec go (i (- end from)) (if (> i 0) (do (put-at t (+ to i -1) (get-at t (+ from i -1))) (go (- i 1)))))))
(def (copy-back p q n) (rec go (i (- n 1)) (if (>= i 0) (do (store8 (+ q (<< i 3)) 0 (load8 (+ p (<< i 3)) 0)) (go (- i 1))))))
(apart (lib-remove (f val) (a val) (at val)) val
  (let (t (need-list 1 "remove" a))
    (if (and (= at 0) (plain-list? t) (> (count-of t) 0))
      (let (list (list-of t) n (load4 list 8) v (at list n))
        (do (list-drops list n) v))
      (let (n (length-of t) i (int-or 2 "remove" at n))
        (do
          (if (and (!= i n) (u< n (- i 1))) (int (wrong-argument 2 "remove" (str-text "position out of bounds"))))
          (let (v (get-at t i))
            (do
              (if (and (plain-list? t) (u< (- i 1) (count-of t)) (= n (count-of t)))
                  (let (p (+ (int (list-of t)) 8 (<< i 3))) (copy8 p (+ p 8) (- n i)))
                (rec go (i i) (if (< i n) (do (put-at t i (get-at t (+ i 1))) (go (+ i 1))))))
              (put-at t (max i n) (val 0))
              v)))))))
(apart (lib-pack (f val) (l val)) val
  (let (t (new-table)) (do (if (list-count l) (lua-append t (int-word 1) l)) (raw-set t (named (str-text "n")) (int-word (list-count l))) t)))
(def MOST-VALUES 999990)
(apart (lib-unpack (f val) (t val) (from val) (to val)) val
  (let (i (int-or 2 "unpack" from 1) j (if (= to 0) (length-of t) (need-int 3 "unpack" to)))
    (if (> i j) (lua-nothing)
      (let (size (- j i))
        (if (not (u< size (- MOST-VALUES 1))) (fails "too many results to unpack")
          (let (n (+ size 1))
          (if (and (> i 0) (plain-list? t)
                   (or (<= j (count-of t)) (and (small? (int-word j)) (not (keys-ahead? (list-of t))))))
            (let (copied (max 0 (min n (- (+ (count-of t) 1) i))) l (list-sized n n copied))
              (do (if copied (copy8 (+ (address l) 16) (+ (int (list-of t)) 8 (<< i 3)) copied)) l))
            (let (l (fixed-list n)) (rec go (k 0) (if (< k n) (do (list-put l k (get-at t (+ i k))) (go (+ k 1))) l))))))))))
(closed (concat-strings (list val) (between val) sep i j) val
  (let (total (rec sum (k i n 0)
                (if (> k j) n
                  (let (v (at list k)) (if (str? v) (sum (+ k 1) (+ n (str-len v))) -1)))))
    ;; A one-byte result is already a canonical string in the list or the separator.
    (if (< total 0) (val 0)
      (and (not sep) (<= total 1))
        (rec find (k i) (let (v (at list k)) (if (or (= total 0) (str-len v)) v (find (+ k 1)))))
      (and (= total 0) (= j (+ i 1))) between
      (let (seplen (if sep (str-len between) 0)
            r (str-room (+ total (* (- j i) seplen)))
            dst (+ (int r) BYTES))
        (rec fill (k i pos dst)
          (let (v (at list k) vn (str-len v))
            (copy pos (+ (int v) BYTES) vn)
            (if (= k j) r
              (let (p (+ pos vn))
                (if sep (do (copy p (+ (int between) BYTES) seplen) (fill (+ k 1) (+ p seplen)))
                  (fill (+ k 1) p))))))))))
(apart (lib-concat (f val) (a val) (b val) (c val) (d val)) val
  (let (t (need-list 1 "concat" a) between (if (= b 0) (val 0) (need-text 2 "concat" b)) sep (and (!= between 0) (> (str-len between) 0))
        i (int-or 3 "concat" c 1) j (if (= d 0) (length-of t) (need-int 4 "concat" d))
        plain (and (> i 0) (plain-list? t) (<= j (count-of t))))
    (if (> i j) (str-text "")
      (= i j)
        (let (v (if plain (at (list-of t) i) (get-at t i)))
          (if (or (str? v) (number? v)) (text-of v)
            (complain (str-join (str-join (str-text "invalid value (") (type-name v)) (str-join (str-text ") at index ") (str-join (int-text i) (str-text " in table for 'concat'")))))))
      (let (fast (if plain (concat-strings (list-of t) between sep i j) (val 0)))
        (if (!= fast 0) fast
          (rec go (i i out (text-buffer))
            (let (v (if plain (at (list-of t) i) (get-at t i)))
              (if (not (or (str? v) (number? v)))
                  (complain (str-join (str-join (str-text "invalid value (") (type-name v)) (str-join (str-text ") at index ") (str-join (int-text i) (str-text " in table for 'concat'")))))
                (let (out (append-all out (text-of v))) (if (= i j) (text-done out) (go (+ i 1) (if sep (append-all out between) out))))))))))))
(apart (lib-move (f val) (a val) (b val) (c val) (d val) (e val)) val
  (let (t (need-list 1 "move" a) from (need-int 2 "move" b) end (need-int 3 "move" c) to (need-int 4 "move" d) u (if (= e 0) t (need-list 5 "move" e)))
    (do
      (if (< end from) 0
        (not (or (> from 0) (< end (+ HIGHEST from)))) (int (wrong-argument 3 "move" (str-text "too many elements to move")))
        (> to (+ (- HIGHEST (+ (- end from) 1)) 1)) (int (wrong-argument 4 "move" (str-text "destination wrap around")))
        (or (> to end) (<= to from) (not (raw-equal t u))) (rec go (i 0) (if (<= i (- end from)) (do (put-at u (+ to i) (get-at t (+ from i))) (go (+ i 1)))))
        (rec go (i (- end from)) (if (>= i 0) (do (put-at u (+ to i) (get-at t (+ from i))) (go (- i 1))))))
      u)))

;; SORTING, with the steps of Lua's own: what it leaves where two elements are equal is what programs see. BY: the function that compares, or nil.
(def (sorts-before? (by val) (a val) (b val)) (if (= by 0) (lua-lt a b) (lua-truth (lua-one-2 by a b))))
(def (swap-in (t val) i (a val) j (b val)) (do (put-at t i a) (put-at t j b)))
(def (out-of-order) (int (fails "invalid order function for sorting")))
(def SMALL-PART 100)
;; LOPSIDED: a part was cut badly once, so its middle is no good place to take a pivot from.
(closed (sort-part (t val) (by val) lo up lopsided)
  (rec go (lo lo up up lopsided lopsided)
    (if (>= lo up) 0
      (do
        (let (a (get-at t lo) b (get-at t up)) (if (sorts-before? by b a) (swap-in t lo b up a)))
        (if (= (- up lo) 1) 0
          (let (p (if (and lopsided (>= (- up lo) SMALL-PART)) (let (part (/ (- up lo) 4)) (+ lo part (% (>> (scrambled up) 1) (* 2 part)))) (/ (+ lo up) 2)))
            (do
              (let (x (get-at t p) a (get-at t lo))
                (if (sorts-before? by x a) (swap-in t p a lo x)
                  (let (b (get-at t up)) (if (sorts-before? by b x) (swap-in t p b up x)))))
              (if (= (- up lo) 2) 0
                (let (x (get-at t p))
                  (do
                    (swap-in t p (get-at t (- up 1)) (- up 1) x)
                    (let (p (pivot-placed t by x lo up) left (< (- p lo) (- up p)) lo-then (if left (+ p 1) lo) up-then (if left up (- p 1)) small (if left (- p lo) (- up p)))
                      (do
                        (if left (sort-part t by lo (- p 1) lopsided) (sort-part t by (+ p 1) up lopsided))
                        (go lo-then up-then (or lopsided (> (/ (- up-then lo-then) 128) small)))))))))))))))
;; Pivot x stands at up - 1. What is smaller goes to its left; gives where it ends up.
(closed (pivot-placed (t val) (by val) (x val) lo up)
  (rec go (i lo j (- up 1))
    (let (i (rec next (i (+ i 1)) (if (sorts-before? by (get-at t i) x) (if (= i (- up 1)) (out-of-order) (next (+ i 1))) i))
          j (rec next (j (- j 1)) (if (sorts-before? by x (get-at t j)) (if (< j i) (out-of-order) (next (- j 1))) j)))
      (if (< j i) (let (a (get-at t (- up 1))) (do (swap-in t (- up 1) (get-at t i) i a) i))
        (let (a (get-at t i)) (do (swap-in t i (get-at t j) j a) (go i j)))))))
;; For a short list of immediate integers, no call or equal-key ordering
;; is observable. Confirm the entire list before moving its first element.
(closed (sort-integers (list val) n)
  (if (rec check (i n) (if (= i 0) 1 (small? (at list i)) (check (- i 1)) 0))
    (rec next (i 2)
      (if (> i n) 1
        (let (x (at list i))
          (do (rec put (j i)
                (if (and (> j 1) (< (int x) (int (at list (- j 1)))))
                  (do (at-set list j (at list (- j 1))) (put (- j 1)))
                  (at-set list j x)))
              (next (+ i 1))))))
    0))
(apart (lib-sort (f val) (a val) (by val)) val
  (let (t (need-list 1 "sort" a) n (length-of t))
    (if (and (!= by 0) (not (lua-function? by))) (bad-argument 2 "sort" by "function")
      (>= n (<< 1 31)) (wrong-argument 1 "sort" (str-text "array too big"))
      (and (= by 0) (u< n 17) (plain-list? t) (<= n (count-of t)) (sort-integers (list-of t) n)) (lua-nothing)
      (do (waits-on) (if (of-c? by) (guards by)) (sort-part t by 1 n 0) (waits-for (lua-nothing))))))
