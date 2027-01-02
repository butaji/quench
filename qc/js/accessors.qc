;; GETTERS AND SETTERS. A field that somebody answers for holds a block: what gives its value, what takes one, what it lets others do, and its own value if it has
;; one. Nobody looks for such a block where there can't be one: which names may have one the texts of the program say before the first function is read.
(def A-GETS 0) (def A-TAKES 1) (def A-LETS 2) (def A-OWN 3)
(def LETS-SHOW 1) (def LETS-CHANGE 2) (def LETS-WRITE 4) (def LETS-ALL 7)
(room ANSWERED-NAMES 512) (room KINS 8)   ; may a class extend Array (js/forms.qc)?
(def (kins?) (load8 KINS 0))
(room ANSWERED-ANY 8)   ; a bit for each name, and whether there is one at all (1), or any name may be one (2)
(def (answered? b)
  (if (>= b 0) (or (= (load8 ANSWERED-ANY 0) 2) (and (load8 ANSWERED-ANY 0) (not (and (made-for b) (let (r (row-of (- (row-count) 1))) (and (= (row-op r) O-CONST) (int? (loadv (pool-slot r) 0))))))))
    (or (= (load8 ANSWERED-ANY 0) 2) (and (load8 ANSWERED-ANY 0) (bit-of-room ANSWERED-NAMES (name-bit (val (- 0 b))))))))
(def (answers (name val)) (do (if (not (load8 ANSWERED-ANY 0)) (store8 ANSWERED-ANY 0 1)) (bit-put-on ANSWERED-NAMES (name-bit name))))
(def (any-answers) (store8 ANSWERED-ANY 0 2))
;; What stands behind `get` or `set`.
(rare (accessor-noted)
  (case (g TOK)
    ('<name>' '<reserved>') (answers (member-name (token)))
    '<string>' (let (p (+ (g START) 1) end (- (g POS) 1)) (if (rec go (q p) (or (>= q end) (and (!= (load1 q 0) 92) (not (digit? (load1 p 0))) (go (+ q 1))))) (answers (identifier p (- end p) 1 end)) (any-answers)))
    ('[' '<number>') (any-answers)
    (let (p (g START) end (g POS)) (if (and (< p end) (starts (load1 p 0) NAME)) (answers (identifier p (- end p) 1 end))))))
;; A function that the program itself gives this name: `name: function` or `name(a, b) {`.
(def (past-blanks p) (rec go (p p) (if (case (load1 p 0) (' ' 10 13 9) 1 0) (go (+ p 1)) p)))
(rare (own-method? p)
  (let (p (past-blanks p) c (load1 p 0))
    (if (= c ':') (= (load8 (past-blanks (+ p 1)) 0) (load8 "function" 8))
      (and (= c '(') (= (load1 (past-blanks (+ 1 (rec go (p (+ p 1)) (if (case (load1 p 0) (')' '(' '{' '"' 39 0) 1 0) p (go (+ p 1)))))) 0) '{')))))
;; What stands behind `defineProperty` and the like: of an object that one path of names says, the name may be written out.
(rare (definition-noted kind)
  (let (p (behind-path (g POS)))
    (if (or (= (load1 p 0) ')') (own-method? (g POS))) 0
      (or (!= kind 2) (!= (load1 p 0) ',')) (any-answers)
      (let (p (behind-path (+ p 1)) q (load1 p 0) end (rec go (e (+ p 1)) (let (c (load1 e 0)) (if (or (= c 0) (= c q) (= c 92)) e (go (+ e 1))))))
        (if (and (or (= q '"') (= q 39)) (= (load1 end 0) q) (> end (+ p 1)) (not (digit? (load1 p 1)))) (answers (identifier (+ p 1) (- end (+ p 1)) 1 end)) (any-answers))))))
(def (behind-path p) (rec go (p p) (let (c (load1 p 0)) (if (or (starts c NAME) (digit? c) (case c (' ' 10 13 9 '(' '.' '#') 1 0)) (go (+ p 1)) p))))
;; 2 if its second argument may be a name that is written out.
(def (definition? (x val)) (case (str-len x)
  14 (* 2 (name-is? x "defineProperty"))
  16 (or (name-is? x "defineProperties") (name-is? x "__defineGetter__") (name-is? x "__defineSetter__"))
  6 (name-is? x "create")
  0))

;; WHAT A PLACE THAT READS OR WRITES SUCH A NAME DOES: it asks what it found whether it is a block.
(room ABOVE-OF 8)   ; the register of what `super` is, +1: `this` is who is asked there
(def (is-a-block r) (emit O-IF 0 (emit-op js-is-type r (constant (reg) (int-word ANSWERED-CODE)) -1) 0))
(def (who-is-asked t) (if (= (+ t 1) (load8 ABOVE-OF 0)) (own-this) t))
(closed (item-read t b k to)
  (if (not (answered? b)) (do (store8 ABOVE-OF 0 0) (emit-op lua-index t k (if (and (< b 0) (< to 0)) k to)))
    (let (d (emit-op lua-index t k (if (< b 0) k -1)))
      (got-from d t) (if (< to 0) d (do (emit O-MOVE to d 0) to)))))
(closed (got-from d t)
  (let (free (g F-FREE) from (g ARG-TOP) mark (max free (+ (max d t) 1)) i (do (s F-FREE mark) (is-a-block d)))
    (arg! (helped js-getter-of d -1 -1)) (arg! (who-is-asked t)) (store8 ABOVE-OF 0 0)
    (let (row (row-of (call-of from 1 0 mark))) (do (one-result row) (store2 row 2 d)))
    (s ARG-TOP from) (aim! i (emit O-END 0 0 0)) (s F-FREE free)))
(closed (item-written t b r)
  (let (k (key-reg t b))
    (if (not (answered? b)) (set t k r)
      (let (free (g F-FREE) from (g ARG-TOP) mark (max free (+ (max r (max t k)) 1)) h (do (s F-FREE mark) (emit-op lua-index t k -1)) i (is-a-block h))
        (arg! (helped js-setter-of h (constant (reg) (lua-bool (load8 JS-STRICT 0))) -1)) (arg! (who-is-asked t)) (arg! r)
        (one-result (row-of (call-of from 2 0 mark)))
        (s ARG-TOP from)
        (let (e (emit O-ELSE 0 0 0)) (do (aim! i e) (set t k r) (aim! e (emit O-END 0 0 0))))
        (s F-FREE free)))
    (store8 ABOVE-OF 0 0)))

;; WHEN THEY RUN
(def (js-block? (x val)) (= (kind-of x) K-VALS))
(apart (js-gives-none (f val) (self val)) val (val 0))
(apart (js-takes-none (f val) (self val) (x val)) val (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text "Cannot set property which has only a getter"))))
(apart (js-block-value (f val) (self val)) val (stay-at (loadv f 24) A-OWN))
(apart (js-block-takes (f val) (self val) (x val)) val (do (stay-put (loadv f 24) A-OWN x) (val 0)))
;; Made by the library itself, as only there the number of a function stays one in a finished program.
(rare (nobody-gives) val (make-closure js-gives-none 0 0))
(rare (nobody-takes (strict val)) val (if (= strict TRUE) (make-closure js-takes-none 0 0) (make-closure js-gives-none 0 0)))
(def (js-getter-of (f val) (b val)) val (let (g (stay-at b A-GETS)) (if g g (nobody-gives))))
(def (js-setter-of (f val) (b val) (strict val)) val (let (g (stay-at b A-TAKES)) (if g g (nobody-takes strict))))
;; What field k of t is, for who reads it in the library.
(def (js-told (t val) (x val)) val (if (js-block? x) (lua-first (lua-call-1 (js-getter-of x x) t)) x))
;; The same by its name.
(closed (js-read (x val) (k val)) val (js-told x (lua-index x k)))
(closed (js-block-of (o val) (k val)) val (let (b (do (only-at-run) (raw-get o k))) (if (js-block? b) b (stay-4 (val 0) (val 0) (int-word 0) (val 0)))))
;; The block for a getter or a setter that the program writes, where the field may have the other one already.
(closed (js-accessor (f val) (t val) (k val) (g val) (how val)) val
  (let (o (js-own-holder t) k (js-key k) b (js-block-of o k))
    (stay-put b (if (& (int-of how) IS-GET) A-GETS A-TAKES) g) (stay-put b A-LETS (int-word (+ LETS-SHOW LETS-CHANGE)))
    b))
;; For the library: o gets the field k that g and s answer for, or a value of its own (LETS-VALUE), in a block if it doesn't let others do all.
(def LETS-VALUE 8)
(closed (js-answers-for (f val) (l val)) val
  (let (o (js-own-holder (lua-pick l 1)) k (js-key (lua-pick l 2)) g (lua-pick l 3) s (lua-pick l 4) lets (int-of (lua-pick l 5)) x (lua-pick l 6) own (& lets LETS-VALUE))
    (if (and (!= o 0) (js-proxy? o)) (do (proxy-asked-with o "define" (js-key-text k k) (js-four f g s (int-word lets) x)) 0)
      (or (= lets (+ LETS-ALL LETS-VALUE)) (and own (= k (js-prototype)) (function-object? (lua-pick l 1)))) (raw-set o k x)   ; `new` reads the prototype itself
      (let (b (do (only-at-run) (stay-4 g s (int-word lets) x)))
        (if own (do (stay-put b A-GETS (fn-holding js-block-value b)) (if (& lets LETS-WRITE) (stay-put b A-TAKES (fn-holding js-block-takes b)))))
        (raw-set o k b)))
    (val 0)))
;; A string owns its length and one read-only field per UTF-16 code unit.
(closed (js-string-field (x val) (k val)) val
  (if (= k (js-length)) (int-word (units x)) (and (int? k) (u< (int-of k) (units x))) (unit-text (unit-at (flat x) (int-of k))) (val 0)))
;; What is known of field k of o, as an array: who gives it, who takes it, what it lets others do, and its value.
(closed (js-block-told (f val) (self val) (x val) (k val)) val
  (let (o (js-own-holder x) k (js-key k) proxy (and (!= o 0) (js-proxy? o)) v (if proxy (proxy-asked o "told" (js-key-text k k)) o (raw-get o k) (str? x) (js-string-field x k) (val 0)))
    (if proxy v (= v 0) (if (and (!= o 0) (js-has? o k)) (js-four f v v (int-word (+ LETS-VALUE LETS-ALL)) v) v)
      (js-block? v) (js-four f (stay-at v A-GETS) (stay-at v A-TAKES) (stay-at v A-LETS) (stay-at v A-OWN))
      (let (lets (if o (- LETS-ALL (and (str? k) (not (js-goes-along? o (+ (listed o) (place-of (layout-of o) k))))))
                    (if (int? k) LETS-SHOW 0)))
        (js-four f (val 0) (val 0) (int-word (+ LETS-VALUE lets)) v)))))
(def (js-four (f val) (a val) (b val) (c val) (d val)) val (js-array-of f (given-list 4 a b c d (val 0) (val 0))))
