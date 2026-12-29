;; WHAT THE PROGRAM REACHES, from its first function on: only that goes into the file, one behind the other. Functions, texts and objects are followed
;; by the same walk: a block says which of them it needs, and an object which others it leads to.
;; A program that can still mix is open: its rows may name any text, so all texts stay, where they are.
(room PLACES (* 8 65536))  ; where the code of each function that is reached will lie
(def (reached-block n) (load8 (+ PLACES (* 8 n)) 0))
(def (lies-at n) (let (b (reached-block n)) (if b (load8 b 8) 0)))
(def (block-behind b) (+ b BLOCK (* 8 (load4 b 20))))
;; Texts and objects. For each word of the memory behind the table 4 bytes: where the one that it lies in begins, + 1; and for the first word of each
;; where that will lie, 1 as long as it is only known to be reached. RULES: what the language says of its objects.
(room ITEMS (<< 1 24))
(room GOES (<< 1 24))
(room RULES 8)
(def SIZE-OF 0) (def FAR 1) (def LEADS-TO 2) (def ALL-SEEN 3) (def MOVED-TO 4)
(def (ask-rules what p to) (call (load8 RULES 0) what p to))
(def (behind-table) (+ (table) TABLE))
(def (word-map map a) (+ map (& (>> (- a (behind-table)) 1) -4)))
(def (in-items a) (u< (- a (behind-table)) (<< 1 25)))
(def (item-at a) (let (n (if (in-items a) (load4 (word-map ITEMS a) 0) 0)) (if n (+ (behind-table) (* 8 (- n 1))) 0)))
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
(def (put-items gap after end d)
  (each-item (behind-table) gap text-bytes put-text-item d)
  (each-item after end object-bytes put-object d))
(def (put-text-item p n d) (do (copy8 (+ (moved-to p) d) p (>> n 3)) d))
(def (put-object p n d) (do (copy8 (+ (moved-to p) d) p (>> n 3)) (ask-rules MOVED-TO p (+ (moved-to p) d)) d))
(room SEEN-BLOCKS (* 4 65536))  ; in the order of their first call
(room SEEN-COUNT 8)
;; MAKE gives a function its code, when it is first asked for: so mix and the printer work only for what the program reaches.
(room MAKE 8)
(def (relocating) (load8 MAKE 0))
;; ONE THING AFTER THE OTHER: code that is needed at the same time lies together. What is `closed` begins something else, as compiling does, so it waits
;; until all that belongs to what is being visited has its place.
(room POSTPONED (* 8 1024))
(room WAIT-COUNT 8)
(room IS-POSTPONED 65536)
(def (visit n)
  (if (or (not (& (load4 (fn n) 32) CLOSED)) (load8 RULES 0)) (visit-now n)
    (not (load1 (+ IS-POSTPONED n) 0)) (let (k (load8 WAIT-COUNT 0)) (do (store1 (+ IS-POSTPONED n) 0 1) (store8 (+ POSTPONED (* 8 k)) 0 n) (store8 WAIT-COUNT 0 (+ k 1))))))
;; Each of them takes its place, and then what these begin in turn, that of the last one first: it is nearest to it.
(def (begin-others from to)
  (do
    (rec go (k from) (if (< k to) (let (p (+ POSTPONED (* 8 k)) n (load8 p 0)) (do (store8 p 0 (load8 WAIT-COUNT 0)) (visit-now n) (go (+ k 1))))))
    (rec go (k (- to 1) end (load8 WAIT-COUNT 0))
      (if (>= k from) (let (start (load8 (+ POSTPONED (* 8 k)) 0)) (do (begin-others start end) (go (- k 1) start)))))))
(def (visit-now n)
  (if (not (reached-block n)) (let (b (block-end)) (call (load8 MAKE 0) n) (if (fn-code (fn n)) (visit-code n b)))))
(def (saved-block offset) (+ (load8 (fn 1) 8) (- offset 1)))
(def (visit-code n fresh)
    (let (f (fn n) offset (load4 f 44)
          b (if offset (let (b (saved-block offset)) (store8 b 0 (fn-code f)) b)
                (and (< fresh (block-end)) (= (load8 fresh 0) (fn-code f))) fresh (wrong "code without a block\n"))
          new (= (load8 b 8) 0))
      (if new (do (store8 b 8 1) (store4 (+ SEEN-BLOCKS (* 4 (load8 SEEN-COUNT 0))) 0 n) (store8 SEEN-COUNT 0 (+ (load8 SEEN-COUNT 0) 1))))
      (store8 (+ PLACES (* 8 n)) 0 b)
      (if new (each-need b visit-need))))
;; A machine call needs code. Only a function passed to mix and its open callees need rows.
(def (visit-open n)
  (visit n)
  ;; Until blocks-kept assigns offsets, 1 marks closed and 2 marks open.
  (let (f (fn n))
    (if (not (load4 f 44)) (do (store4 f 44 1) (if (open-block f) (do (store4 f 44 2) (visit-rows f 0)))))))
(def (visit-rows f i)
  (if (< i (fn-count f))
    (let (g (callee (row-at (fn-rows f) i)))
      (if g (if (or (rare g) (& (load4 (fn g) 32) CLOSED)) (visit g) (visit-open g)))
      (visit-rows f (+ i 1)))))
(def (seen-block i) (reached-block (load4 (+ SEEN-BLOCKS (* 4 i)) 0)))
;; The parts that an open program may be given at any time come first.
(room PARTS-FROM 8)
(def (place-code) (do (place-blocks (load8 PARTS-FROM 0) (load8 SEEN-COUNT 0)) (place-blocks 0 (load8 PARTS-FROM 0))))
(def (place-blocks i end)
  (if (< i end)
    (let (b (seen-block i)) (store8 b 8 (room-in-file (block-bytes b) (>> (load4 b 16) 24))) (place-blocks (+ i 1) end))))
(def (visit-kin n given) (if (and (< n (made)) (& (fn-notes (fn n)) FAMILY)) (do (store4 (fn n) 32 (| (load4 (fn n) 32) given)) (visit-value n))))
(def (each-need b f)
  (rec go (p (+ b BLOCK)) (if (< p (block-behind b)) (do (call f (need-kind p) (load4 p 4)) (go (+ p 8))))))
;; A number from which others of its family may be worked out needs them all.
(def (visit-value n)
  (if (not (load1 (+ AS-VALUE n) 0))
    (do (store1 (+ AS-VALUE n) 0 1) (if (or (load8 RULES 0) (entry-only? (fn n)) (& (load4 (fn n) 32) CLOSED) (not (& (load4 (fn n) 32) GIVEN-AWAY))) (visit n) (visit-open n)) (if (& (fn-notes (fn n)) FAMILY) (let (given (& (load4 (fn n) 32) GIVEN-AWAY)) (visit-kin (+ n 1) given) (visit-kin (- n 1) given))))))
(def (visit-need kind to) (case kind TO-VALUE (visit-value to) TO-FUNCTION (visit to) (if (load8 RULES 0) (ask-rules FAR (+ (table) to) 0) 0)))
(def (put-code d)
  (rec go (i 0) (if (< i (load8 SEEN-COUNT 0)) (do (link (seen-block i) d) (go (+ i 1))))))
;; Resolve each reference once at its final address. A block placed in a file is written D bytes further on.
(def (link b d)
  (let (place (load8 b 8) at (if place (+ place d) (load8 b 0)))
    (if place (copy at (load8 b 0) (block-bytes b)))
    (rec go (p (+ b BLOCK))
      (if (< p (block-behind b))
        (let (to (load4 p 4) from (+ at (need-at p)))
          (case (need-kind p) TO-ADDRESS (reach from (+ d (- (moved-to (+ (table) to)) (need-behind p))))
            TO-FUNCTION (reach from (if place (+ d (lies-at to)) (fn-code (fn to))))
            TO-WHOLE (store8 from 0 (+ (load8 from 0) (- (moved-to (+ (table) to)) (+ (table) to))))
            TO-OFFSET
              (let (n (- (moved-to (+ (table) to)) (+ (table) TABLE)) w (load4 from 0) size (>> (& w 0xc0000000) 30) clear (^ 0x013ffc00 -1))
                (if (and (= (& n (- (<< 1 size) 1)) 0) (u< (>> n size) 4096))
                  (store4 from 0 (| (& w clear) 0x01000000 (<< (>> n size) 10)))
                  (if (u< n 256) (store4 from 0 (| (& w clear) (<< n 12)))
                    (wrong "object offset too far\n"))))
            0)
          (go (+ p 8)))))
    (fold-loops at (block-bytes b))
    (fold-true-loops at (block-bytes b))
    (fold-loop-bounds at (block-bytes b))))

;; Turn the end of a counted for-loop from
;;   cmp idx, limit; b.ge done; add idx, 1; b loop
;; into
;;   add idx, 1; cmp idx, limit; b.le loop; nop
;; A numeric for variable is dead after its loop, and one branch per round remains.
(def (fold-loops at size)
  (rec go (p at end (+ at size))
    (if (> (+ p 16) end)
      0
      (do
        (let (w0 (load4 p 0) w1 (load4 (+ p 4) 0) w2 (load4 (+ p 8) 0) w3 (load4 (+ p 12) 0)
              idx (>> (& w0 0x3e0) 5) lim (>> (& w0 0x1f0000) 16)
              add (| 0x91000400 (<< idx 5) idx)
              sub (| 0xd1000400 (<< idx 5) idx)
              raw (& w3 0x3ffffff) back (if (& raw 0x2000000) (- raw 0x4000000) raw)
              inc (and (= (& w0 0xffe0001f) 0xeb00001f) (< idx 31) (< lim 31)
                       (= (& w1 0xff00001f) 0x5400000a) (= (>> (& w1 0x00ffffe0) 5) 3)
                       (= w2 add) (= (& w3 0xfc000000) 0x14000000) (< back -1) (< (+ back 1) 0x40000))
              dec (and (= (& w0 0xffe0001f) 0xeb00001f) (< idx 31) (< lim 31)
                       (= (& w1 0xff00001f) 0x5400000d) (= (>> (& w1 0x00ffffe0) 5) 3)
                       (= w2 sub) (= (& w3 0xfc000000) 0x14000000) (< back -1) (< (+ back 1) 0x40000)))
          (if (or inc dec)
            (do (store4 p 0 w2)
                (store4 (+ p 4) 0 w0)
                (store4 (+ p 8) 0 (| 0x54000000 (if inc 13 10) (<< (& (+ back 1) 0x7ffff) 5)))
                (store4 (+ p 12) 0 0xd503201f)))
        (go (+ p 4) end))))))

;; Makes all that function MAIN leads to. RULES: what the language says of its objects, which lie from AFTER on, and
;; START of those that change; 0 for an open program: its rows may name any text, and its
;; mix may be given each function that is a value somewhere outside of `own` files and call the three of each form.
(def (demand main make gap after start rules)
  (store8 MAKE 0 make)
  (store8 RULES 0 rules)
  (if rules (do (items-in (behind-table) gap text-bytes) (items-in after (take 0) object-bytes)))
  (store8 WAIT-COUNT 0 0) (store8 PARTS-FROM 0 0)
  (visit-now main)
  (begin-others 0 (load8 WAIT-COUNT 0))
  (if rules (ask-rules ALL-SEEN start 0)
    (if (opens?)
      (do (store8 PARTS-FROM 0 (load8 SEEN-COUNT 0)) (store8 WAIT-COUNT 0 0)
          (rec go (n FIRST-OWN) (if (< n (made)) (do (if (or (part? n) (and (& (fn-notes (fn n)) VALUE) (& (load4 (fn n) 32) GIVEN-AWAY))) (visit-value n)) (go (+ n 1)))))
          (begin-others 0 (load8 WAIT-COUNT 0))))))


;; When a loop rotates a boolean test whose one way sets the true flag and the
;; other sets false, both meet before a test of that flag. Skip setting true on
;; the continuing way: the loop test already guarantees it.
(def (writes-d w d)
  (or (= (& w 31) d) (= (>> (& w 0x00007c00) 10) d)))
(def (is-test w)
  (or (= (& w 0x7e000000) 0x36000000) (= (& w 0x7e000000) 0x34000000)
      (= (& w 0x7c000000) 0x14000000) (= (& w 0xfe000010) 0x54000000)))
(def (mov-to w d s)
  (and (= (& w 0xffe0ffe0) 0xaa0003e0) (= (& w 31) d) (= (>> (& w 0x001f0000) 16) s)))
(def (clean q end d)
  (rec go (q q)
    (or (>= q end)
        (let (w (load4 q 0)) (and (or (not (writes-d w d)) (is-test w)) (go (+ q 4)))))))
(def (pre-ok q lp d)
  (rec go (q q seen 0)
    (if (>= q lp) seen
      (let (w (load4 q 0))
        (if (mov-to w d 28) (go (+ q 4) 1)
          (if (and (writes-d w d) (not (is-test w))) (go (+ q 4) 0) (go (+ q 4) seen)))))))
(def (fold-true-loops at size)
  (rec go (p at end (+ at size))
    (if (> (+ p 28) end)
      0
      (do
        (let (w0 (load4 p 0) w1 (load4 (+ p 4) 0) w3 (load4 (+ p 12) 0)
              w4 (load4 (+ p 16) 0) w6 (load4 (+ p 24) 0)
              d (& w1 31) f (>> (& w1 0x001f0000) 16) s (>> (& w4 0x001f0000) 16)
              raw (>> (& w6 0x0007ffe0) 5) off (if (& raw 0x2000) (- raw 0x4000) raw)
              lp (+ (+ p 24) (* 4 off))
              beg (if (> (- lp 64) at) (- lp 64) at)
              ok (and (= (& w0 0xfffffff0) 0x54000080) (< d 31)
                      (= f 23) (= (& w1 0xffe0ffe0) 0xaa0003e0)
                      (= w3 0x14000002)
                      (= (& w4 0xffe0ffe0) 0xaa0003e0) (= s 28)
                      (= (& w6 0xfff8001f) (| 0x36000000 d))
                      (> lp at) (< lp p)
                      (clean lp p d)
                      (not (writes-d (load4 (+ p 8) 0) d))
                      (not (writes-d (load4 (+ p 20) 0) d))
                      (pre-ok beg lp d)))
          (do
            (if ok (store4 p 0 (+ w0 0x20)))
            (go (+ p 4) end)))))))


;; A back edge that continues only within a limit has just checked the same
;; bound that the loop starts by checking. Go straight to the body on that edge.
(def (fold-loop-bounds at size)
  (let (end (+ at size))
    (rec go (p (+ at 8))
      (if (> (+ p 4) end)
        0
        (do
          (let (w (load4 p 0) imm (& (>> w 5) 0x7ffff)
                off (if (& imm 0x40000) (- imm 0x80000) imm)
                to (+ p (* 4 off))
                cc (& w 15))
            (if (and (= (& w 0xff000010) 0x54000000)
                     (< off -1) (>= to at) (<= (+ to 8) end)
                     (let (cmp (load4 (- p 4) 0) top (load4 to 0) br (load4 (+ to 4) 0)
                           rn (>> (& cmp 0x3e0) 5) rm (>> (& cmp 0x1f0000) 16)
                           want (if (= cc 13) 11 (if (= cc 11) 13 (if (= cc 9) 3 (if (= cc 3) 9 -1)))))
                       (and (= (& cmp 0xffe0fc1f) 0xeb00001f)
                            (= (& top 0xffe0fc1f) 0xeb00001f)
                            (= (>> (& top 0x3e0) 5) rm)
                            (= (>> (& top 0x1f0000) 16) rn)
                            (= (& br 0xff00001f) (| 0x54000000 want)))))
              (store4 p 0 (| (& w 0xff00001f) (<< (& (+ off 2) 0x7ffff) 5)))))
          (go (+ p 4)))))))
