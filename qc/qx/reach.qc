;; WHAT THE PROGRAM REACHES, from its first function on: only that goes into the file, one behind the other. Functions, texts and objects are followed
;; by the same walk: a block says which of them it needs, and an object which others it leads to.
;; A program that can still mix is open: its rows may name any text, so all texts stay, where they are.
(room PLACES (* 8 65536))  ; where the code of each function that is reached will lie
(def (lies-at n) (load8 (+ PLACES (* 8 n)) 0))
(def (block-behind b) (+ b BLOCK (* 8 (load4 b 20))))
(def (block-of code) (rec go (b BLOCKS) (if (= b (block-end)) (wrong "code without a block\n") (= (load8 b 0) code) b (go (block-behind b)))))
;; Texts and objects. For each word of the memory behind the table 4 bytes: where the one that it lies in begins, + 1; and for the first word of each
;; where that will lie, 1 as long as it is only known to be reached. RULES: what the language says of its objects.
(room ITEMS (<< 1 24))
(room GOES (<< 1 24))
(room RULES 8)
(def SIZE-OF 0) (def FAR 1) (def LEADS-TO 2) (def ALL-SEEN 3) (def MOVED-TO 4)
(def (ask-rules what p to) (call (load8 RULES 0) what p to))
(def (behind-table) (+ (table) TABLE))
(def (word-map map a) (+ map (& (>> (- a (behind-table)) 1) -4)))
(def (item-at a) (let (n (if (u< (- a (behind-table)) (<< 1 25)) (load4 (word-map ITEMS a) 0) 0)) (if n (+ (behind-table) (* 8 (- n 1))) 0)))
(def (place-now p) (load4 (word-map GOES p) 0))
(def (items-in from to size)
  (rec go (p from)
    (if (< p to)
      (let (next (+ p (call size p)))
        (do (rec each (q p) (if (< q next) (do (store4 (word-map ITEMS q) 0 (+ (>> (- p (behind-table)) 3) 1)) (each (+ q 8))))) (go next))))))
(def (text-bytes p) (& (+ (load8 p 0) 16) -8))
(def (object-bytes p) (ask-rules SIZE-OF p 0))
(def (visit-item a) (let (p (item-at a)) (if (and p (= (place-now p) 0)) (do (store4 (word-map GOES p) 0 1) (ask-rules LEADS-TO p 0)))))
(def (moved-to a) (let (p (item-at a)) (if p (+ (behind-table) (place-now p) (- a p)) a)))
;; Those from FROM to TO that are reached get their places, one directly behind the other. Gives the end.
(def (each-item from to size f x) (rec go (p from x x) (if (< p to) (go (+ p (call size p)) (if (place-now p) (call f p (call size p) x) x)) x)))
(def (sum-item p n x) (+ x n))
(def (place-item p n x) (do (store4 (word-map GOES p) 0 (- x (behind-table))) (+ x n)))
(def (place-items from to size) (each-item from to size place-item (room-in-file (each-item from to size sum-item 0) 0)))
(def (put-text-item p n d) (do (copy8 (+ (moved-to p) d) p (>> n 3)) d))
(def (put-object p n d) (do (copy8 (+ (moved-to p) d) p (>> n 3)) (ask-rules MOVED-TO p (+ (moved-to p) d)) d))
(room SEEN-BLOCKS (* 4 65536))  ; in the order of their first call
(room SEEN-COUNT 8)
;; MAKE gives a function its code, when it is first asked for: so mix and the printer work only for what the program reaches.
(room MAKE 8)
(def (visit n)
  (if (not (lies-at n)) (do (call (load8 MAKE 0) n) (if (fn-code (fn n)) (visit-code n)))))
(def (visit-code n)
    (let (b (block-of (fn-code (fn n)))
          new (= (load8 b 8) 0))
      (if new (do (store8 b 8 1) (store4 (+ SEEN-BLOCKS (* 4 (load8 SEEN-COUNT 0))) 0 n) (store8 SEEN-COUNT 0 (+ (load8 SEEN-COUNT 0) 1))))
      (store8 (+ PLACES (* 8 n)) 0 b)
      (if new (each-need b visit-need))
      (if (and (not (load8 RULES 0)) (open-block (fn n))) (visit-rows (fn n) 0))))
;; What a program that can still mix makes of the rows calls what they call.
(def (visit-rows f i) (if (< i (fn-count f)) (let (g (callee (row-at (fn-rows f) i))) (do (if g (visit g)) (visit-rows f (+ i 1))))))
(def (place-code)
  (rec go (i 0)
    (if (< i (load8 SEEN-COUNT 0))
      (let (b (lies-at (load4 (+ SEEN-BLOCKS (* 4 i)) 0))) (do (store8 b 8 (room-in-file (block-bytes b) (>> (load4 b 16) 24))) (go (+ i 1))))))
  (rec go (n FIRST-OWN) (if (< n (made)) (do (if (lies-at n) (store8 (+ PLACES (* 8 n)) 0 (load8 (lies-at n) 8))) (go (+ n 1))))))
(def (visit-kin n) (if (and (< n (made)) (& (fn-notes (fn n)) FAMILY)) (visit-value n)))
(def (each-need b f)
  (rec go (p (+ b BLOCK)) (if (< p (block-behind b)) (do (call f (need-kind p) (load4 p 4)) (go (+ p 8))))))
;; A number from which others of its family may be worked out needs them all.
(def (visit-value n)
  (if (not (load1 (+ AS-VALUE n) 0))
    (do (store1 (+ AS-VALUE n) 0 1) (visit n) (if (& (fn-notes (fn n)) FAMILY) (do (visit-kin (+ n 1)) (visit-kin (- n 1)))))))
(def (visit-need kind to) (case kind TO-VALUE (visit-value to) TO-FUNCTION (visit to) (if (load8 RULES 0) (ask-rules FAR (+ (table) to) 0) 0)))
;; The code at its new place, seen D bytes further on while it is written.
(def (moved-block b d)
  (let (at (+ (load8 b 8) d))
    (copy at (load8 b 0) (block-bytes b))
    (rec go (p (+ b BLOCK))
      (if (< p (block-behind b))
        (let (to (load4 p 4) from (+ at (need-at p)))
          (case (need-kind p) TO-ADDRESS (reach from (+ d (- (moved-to (+ (table) to)) (need-behind p)))) TO-FUNCTION (reach from (+ d (lies-at to)))
            TO-WHOLE (store8 from 0 (+ (load8 from 0) (- (moved-to (+ (table) to)) (+ (table) to)))) 0)
          (go (+ p 8)))))))

;; Makes all that function MAIN leads to. RULES: what the language says of its objects, which lie from AFTER on, and
;; START of those that change; 0 for an open program: its rows may name any text, and its
;; mix may be given each function that is a value somewhere and call the three of each form.
(def (demand main make gap after start rules)
  (store8 MAKE 0 make)
  (store8 RULES 0 rules)
  (if rules (do (items-in (behind-table) gap text-bytes) (items-in after (take 0) object-bytes)))
  (visit main)
  (if rules (ask-rules ALL-SEEN start 0) (rec go (n FIRST-OWN) (if (< n (made)) (do (if (or (part? n) (& (fn-notes (fn n)) VALUE)) (visit-value n)) (go (+ n 1)))))))
