;; ONCE: a parser may use a register for many values, one after the other. Here each value gets a register of its own, and the facts that mix asks for:
;; its kind and who reads it last. One walk forward. What a register holds is a node: a value that a row writes, or a meeting of several ways.
;; Only where a meeting is read are the values that meet there one register; so what is dead never ties others together.
(use "core/write.qc")
(room NODES 8)
(room NODE (* 24 (<< 1 22)))                 ; the node it is one with 4, read 4, what meets 8 (first of a list), new register + 1 4, kind 4
(def (node n) (+ NODE (* 24 n)))
(def (new-node k) (let (n (load8 NODES 0) p (node n)) (store8 NODES 0 (+ n 1)) (store4 p 0 n) (store4 p 4 0) (store8 p 8 0) (store4 p 16 0) (store4 p 20 k) n))
(def (one-with n) (let (up (load4 (node n) 0)) (if (= up n) n (let (top (one-with up)) (store4 (node n) 0 top) top))))
(def (tie n m)
  (let (a (one-with n) b (one-with m))
    (if (!= a b) (do (if (!= (load4 (node a) 20) (load4 (node b) 20)) (store4 (node a) 20 VAL)) (store4 (node b) 0 a)))))
;; An input of meeting n: next one 8, node 8.
(def (meet n m)
  (let (i (own 16)) (store8 i 0 (load8 (node n) 8)) (store8 i 8 m) (store8 (node n) 8 i) (if (load4 (node n) 4) (do (is-read m) (tie n m)))))
(def (is-read n)
  (if (not (load4 (node n) 4))
    (do (store4 (node n) 4 1)
        (rec go (i (load8 (node n) 8)) (if i (do (is-read (load8 i 8)) (tie n (load8 i 8)) (go (load8 i 0))))))))

;; What each register holds now, 8 bytes each; ALIVE-NOW: the row at hand can be reached.
(room HOLDS 8)
(room ALIVE-NOW 8)
(room MANY 8)
(room LATE 16)                               ; what a call gives: register + 1 (0: no call) and node; held only behind the call's `args` rows, which read the old ones
(def (holds r) (load8 (+ (load8 HOLDS 0) (* 8 r)) 0))
(def (holds! r n) (store8 (+ (load8 HOLDS 0) (* 8 r)) 0 n))
(def (state) (let (n (load8 MANY 0) s (own (* 8 n))) (copy8 s (load8 HOLDS 0) n) s))
;; The state S (0: nobody came) meets the one at hand; the result is the one at hand.
(def (both-ways s)
  (if (= s 0) 0
    (not (load8 ALIVE-NOW 0)) (do (copy8 (load8 HOLDS 0) s (load8 MANY 0)) (store8 ALIVE-NOW 0 1))
    (rec go (r 0)
      (if (< r (load8 MANY 0))
        (let (x (load8 (+ s (* 8 r)) 0) y (holds r))
          (if (!= x y) (let (n (new-node (load4 (node x) 20))) (meet n x) (meet n y) (holds! r n)))
          (go (+ r 1)))))))
;; What is at hand goes to a place where others arrive too: the state there.
(def (and-here s) (if (not (load8 ALIVE-NOW 0)) s (let (now (state)) (both-ways s) (let (met (state)) (copy8 (load8 HOLDS 0) now (load8 MANY 0)) met))))

;; An open block: its row 8, the state before it or at a loop's head 8, the state of those who left it 8, outer one 8.
(room BLOCKS 8)
(room SEEN-BY 8)
(def (seen-at i) (+ (load8 SEEN-BY 0) (* 24 i)))
(def (once f)
  (let (n (fn-count f) old (fn-registers f) params (fn-params f) rows (own (* ROW n)))
    (store8 NODES 0 0) (store8 MANY 0 old) (store8 HOLDS 0 (own (* 8 old))) (store8 ALIVE-NOW 0 1) (store8 BLOCKS 0 0) (store8 LATE 0 0) (store8 SEEN-BY 0 (own (* 24 n)))
    (rec go (r 0) (if (< r old) (do (holds! r (new-node VAL)) (go (+ r 1)))))
    (rec go (i 0) (if (< i n) (do (value-row f i) (go (+ i 1)))))
    ;; The new registers: the parameters first.
    (let (count (rec go (r 0) (if (< r params) (do (number r r) (go (+ r 1))) r))
          count (rec go (i 0 k count)
                  (if (= i n) k
                    (let (r (row-at (fn-rows f) i) to (row-at rows i) op (row-op r) at (seen-at i))
                      (store8 to 0 (load8 r 0))
                      (go (+ i 1) (numbered to at 2 (numbered to at 1 (numbered to at 0 k)))))))
          facts (own (* FACT count)))
      (rec go (n 0) (if (< n (load8 NODES 0)) (do (if (load4 (node n) 16) (let (p (+ facts (* FACT (- (load4 (node n) 16) 1)))) (store8 p 0 LOWEST) (store8 p 8 HIGHEST) (store8 p 16 (<< (load4 (node n) 20) 48)))) (go (+ n 1)))))
      (store8 f 0 rows) (store8 f 16 facts) (store2 f 36 count)
      (noted f))))
(def (number n r) (store4 (node (one-with n)) 16 (+ r 1)))
;; Field j of the row (d, a, b) if it is a register; k registers are taken.
(def (numbered to at j k)
  (let (n (load8 (+ at (* 8 j)) 0))
    (if (= n 0) k
      (let (top (one-with (- n 1)) have (load4 (node top) 16))
        (if (not have) (number top k))
        (store2 (+ to 2 (* 2 j)) 0 (- (load4 (node top) 16) 1))
        (+ k (not have))))))
(def (value-row f i)
  (let (r (row-at (fn-rows f) i) op (row-op r) at (seen-at i) b (load8 BLOCKS 0))
    (rec go (j 0) (if (< j 3) (do (store8 (+ at (* 8 j)) 0 0) (go (+ j 1)))))
    (if (and (!= op 11) (load8 LATE 0)) (do (holds! (- (load8 LATE 0) 1) (load8 LATE 8)) (store8 LATE 0 0)))
    (if (reads-d op) (at-field at 0 (row-d r)))
    (if (reads-a op) (at-field at 1 (row-a r)))
    (if (reads-b op) (at-field at 2 (row-b r)))
    (case op
      2 (open-block i (state))
      3 (do (store8 b 16 (and-here 0)) (copy8 (load8 HOLDS 0) (load8 b 8) (load8 MANY 0)) (store8 b 8 0) (store8 ALIVE-NOW 0 1))
      5 (do (rec go (k 0) (if (< k (load8 MANY 0)) (let (n (new-node (load4 (node (holds k)) 20))) (meet n (holds k)) (holds! k n) (go (+ k 1))))) (open-block i (state)))
      6 (let (l (block-at f (row-place r) 0) s (load8 l 8))
          (if (load8 ALIVE-NOW 0) (rec go (k 0) (if (< k (load8 MANY 0)) (do (meet (load8 (+ s (* 8 k)) 0) (holds k)) (go (+ k 1))))))
          (store8 ALIVE-NOW 0 0))
      7 (let (l (block-at f (row-place r) 1)) (store8 l 16 (and-here (load8 l 16))) (store8 ALIVE-NOW 0 0))
      4 (do (if (= (row-op (row-at (fn-rows f) (load8 b 0))) 2) (both-ways (load8 b 8))) (both-ways (load8 b 16)) (store8 BLOCKS 0 (load8 b 24)))
      (8 15) (store8 ALIVE-NOW 0 0)
      (if (writes op) (let (n (new-node (kind-given op))) (store8 LATE 0 (+ (row-d r) 1)) (store8 LATE 8 n) (store8 at 0 (+ n 1)))))))
(def (at-field at j r) (if (!= r NONE) (let (n (holds r)) (is-read n) (store8 (+ at (* 8 j)) 0 (+ n 1)))))
(def (kind-given op) (if (or (u< op 2) (u< (- op 9) 2) (= op 14)) VAL (< op FIRST-OWN) (result op) (& (>> (fn-notes (fn op)) 8) 3)))
(def (open-block i s) (let (b (own 32)) (store8 b 0 i) (store8 b 8 s) (store8 b 16 0) (store8 b 24 (load8 BLOCKS 0)) (store8 BLOCKS 0 b)))
;; The open loop at that row, or the one that ends there.
(def (block-at f place ends)
  (rec go (b (load8 BLOCKS 0)) (let (i (load8 b 0) r (row-at (fn-rows f) i)) (if (and (= (row-op r) 5) (= (if ends (row-place r) i) place)) b (go (load8 b 24))))))
