;; ROUNDS. What a round of a loop makes and nobody keeps is given back at its end, all at once: the next round finds the same room, still at hand, and no
;; collection has to look at it. The parser marks each round (`lua-mark`, `lua-free`), and the facts prove whether anything that is there longer, an
;; older object or a variable, may get hold of something new. An older object that only grows does so at a rare place, which says it itself (`kept-from`).
(use "lua/facts.qc")
(room ROUNDS 65536)        ; for each one, by its number: PROVED, or that some version of it isn't
(def PROVED 1) (def UNPROVED 2)
;; The one that is looked at: its number among all, function, first and last row, how many functions are called in it.
(room THIS-ROUND 40)
(room CALLED-IN (* 8 65536))
(room CALLED-ROUND (* 4 65536)) ; for each function the last round that calls it, and the last one that makes it
(room MADE-ROUND (* 4 65536))
(def OLD -14)              ; fact of an object: the last round that may find an older one like it
(def (stamp) (load8 THIS-ROUND 0))
(def (calls-in n) (if (!= (load4 (+ CALLED-ROUND (* 4 n)) 0) (stamp)) (do (store4 (+ CALLED-ROUND (* 4 n)) 0 (stamp)) (store8 (nth CALLED-IN (load8 THIS-ROUND 32)) 0 n) (store8 THIS-ROUND 32 (+ (load8 THIS-ROUND 32) 1)))))
(def (row-in-round? pc)
  (or (u< (- pc (load8 THIS-ROUND 16)) (- (load8 THIS-ROUND 24) (load8 THIS-ROUND 16)))
    (rec go (i 0) (and (< i (load8 THIS-ROUND 32)) (or (let (f (fn (load8 (nth CALLED-IN i) 0))) (u< (- pc (fn-rows f)) (* ROW (fn-count f)))) (go (+ i 1)))))))
(def (held-object? m) (and (one-of m) (or (= (& m 255) K-TABLE) (= (& m 255) K-VALS) (= (& m 255) K-LIST) (is-function m))))
;; May one of s have been made in this round? A boxed integer says so itself.
(def (new-one? m) (if (< m 0) 0 (= m K-INT) 0 (not (held-object? m)) 1 (is-function m) (= (load4 (+ MADE-ROUND (* 4 (origin (>> m 8)))) 0) (stamp)) (row-in-round? (>> m 8))))
(def (some-new? p)
  (and (<= (load8 p 16) BELOW-TAG) (or (> (load8 p 24) 0) (< (load8 p 16) (<< T-BOOL TAG)))
    (let (s (being-in p)) (if (< s 0) 0 (some-of s new-one?)))))
;; Facts are settled. A missing edge cannot retain an object.
(def (old? m) (let (p (find-fact m OLD 0)) (and p (= (load8 p 16) (stamp)))))
;; Calls g with each row of the round and function that it is in, until it gives 1.
(closed (row-of-round g)
  (or (rec go (pc (load8 THIS-ROUND 16)) (and (< pc (load8 THIS-ROUND 24)) (or (call g pc (load8 THIS-ROUND 8)) (go (+ pc (* ROW (row-width pc)))))))
    (rec next (i 0)
      (and (< i (load8 THIS-ROUND 32))
        (let (n (load8 (nth CALLED-IN i) 0) f (fn n))
          (or (rec go (k 0) (and (< k (fn-count f)) (or (call g (row-at (fn-rows f) k) n) (go (+ k (row-width (row-at (fn-rows f) k))))))) (next (+ i 1))))))))
(def (runs pc) (if (and (is-call (row-op pc)) (let (at (call-at pc)) (| (load8 at 0) (load8 at 24) (load8 at 32)))) (callee pc) 0))   ; 0 also for a row that no way leads to
(def (calls? g) (or (= g lua-one-list) (= g lua-call-list) (u< (- g lua-one-0) (* 2 CALL-LIST))))
;; Finds all that is called. Gives 1 if that isn't known.
(closed (follows pc n)
  (let (g (runs pc) at (call-at pc))
    (if (= g lua-closure) (do (store4 (+ MADE-ROUND (* 4 (origin (load8 (+ (fn-constants (fn n)) (* 8 (pool-place (last-put (fn n) (row-a pc) pc)))) 0)))) 0 (stamp)) 0)
      (= g lua-close-vars) 1
      (not (calls? g)) 0
      (load8 at 0) (do (calls-in (version-of-call at)) 0)
      (some-of (load8 at 24) follows-one))))
(closed (follows-one m)
  (let (f (>> m 8))
    (if (not (and (one-of m) (is-function m))) 1 (>= f (load8 FIRST-LUA 0)) (do (calls-in f) 0)
      (!= (& (what-done f) ACTS) 0))))
;; From older objects only older ones are reached, as long as none gets hold of a new one.
(room TO-REACH (* 8 65536))
(room REACH-COUNT 8)
(def (reaches s) (if (>= s 0) (each-of s reaches-one 0)))
(def (reaches-one m x)
  (if (not (one-of m)) (if (or (= m 0) (= m ANYTHING) (= m K-TABLE) (= m UNSEEN)) (reach-lost))
    (and (held-object? m) (not (old? m))) (do (store8 (fact-place m OLD) 16 (stamp)) (store8 (nth TO-REACH (load8 REACH-COUNT 0)) 0 m) (store8 REACH-COUNT 0 (+ (load8 REACH-COUNT 0) 1)))))
(def (reach-lost) (if (not (old? UNSEEN)) (do (store8 (fact-place UNSEEN OLD) 16 (stamp)) (reaches-in UNSEEN) (rec go (i 0) (if (< i (load8 LOST-COUNT 0)) (do (reaches-one (load8 (+ LOST (<< i 3)) 0) 0) (go (+ i 1))))))))
(def (reaches-in m)
  (let (p (known-fact m META)) (if p (reaches (being-in p))))
  (let (all (find-fact m EVERY 0))
    (if all (rec go (q (load8 all 48)) (if q (do (if (some? q) (reaches (being-in q))) (go (load8 q 48))))))))
(def (reached-all)
  (let (n (- (load8 REACH-COUNT 0) 1)) (if (>= n 0) (do (store8 REACH-COUNT 0 n) (reaches-in (load8 (nth TO-REACH n) 0)) (reached-all)))))
(def (reaches-from pc n) (if (calls? (runs pc)) (rec go (i 0 s (load8 (call-at pc) 24)) (if (< i (many-in s)) (do (if (not (new-one? (being-at s i))) (reaches-one (being-at s i) 0)) (go (+ i 1) s)))) 0) 0)
;; Does this row give something new to an older object?
(closed (gives-away pc n)
  (let (g (runs pc) at (call-at pc) k (>> (load8 at 32) 16))
    (case g
      (lua-set-index lua-field) (into-older? (load8 at 24) k)
      lua-append (into-older? (load8 at 24) ELEMENT)
      (if (= (row-op pc) O-STORE8) (into-older? (load8 at 24) (+ (row-b pc) 0x100000000))
        (and (calls? g) (among (| K-FN (<< lib-setmetatable 8)) (load8 at 24))) (into-older? (load8 at 8) META)
        0))))
(closed (into-older? s k)
  (if (< s 0) 0
    (rec go (i 0)
      (and (< i (many-in s))
        (let (m (being-at s i))
          (or (if (not (held-object? m)) (!= m K-STR) (old? m) (or (= k ANY-KEY) (let (p (known-fact m k)) (and p (some-new? p)))) 0) (go (+ i 1))))))))
;; Does variable R get something new in row PC of the round that is read behind it, or in the next one?
(closed (stays-in pc n)
  (let (f (fn n)) (and (writes (row-op pc)) (read-later? f (row-d pc) (row-number f (load8 THIS-ROUND 16)) (row-number f (load8 THIS-ROUND 24))) (new-in? f pc 0))))
;; Behind the round, or in the next one of this loop or of one around it.
(closed (read-later? f r from to)
  (or (>= (first-use f r to (fn-count f)) 0)
    (rec go (i 0 inner 0)
      (if (= i from) (>= (first-use f r inner to) 0)
        (and (= (row-op (row-at (fn-rows f) i)) O-LOOP) (> (branch-end (fn-rows f) i) to))
          (or (>= (first-use f r (+ i 1) from) 0) (go (+ i 1) (+ i 1)))
        (go (+ i 1) inner)))))
(def (among-ops op) (case op (lua-len lua-eq lua-ne lua-lt lua-le lua-not lua-bool lua-truth lua-flip lua-some lua-for-first lua-for-last lua-for-next lua-mark lua-floor lua-floor-back lua-free) 1 0))   ; what they give is no object
(closed (new-in? f pc depth)
  (let (op (row-op pc))
    (if (or (= op O-CONST) (and (>= op lua-add) (<= op lua-bnot)) (among-ops op)) 0
      (= op O-MOVE) (let (at (last-put f (row-a pc) pc)) (or (not at) (> depth 8) (new-in? f at (+ depth 1))))
      (and (is-call op) (not (runs pc))) 0
      (let (p (known-fact (int pc) ROW-GIVES)) (or (not p) (some-new? p))))))
(def (makes-new pc n) (case (runs pc) (lua-table lua-closure lua-cell lua-list lua-rest lua-concat) 1 0))
;; SOME OF THEM. Where a round can't give back all, those of its tables that nobody older gets lie in the region, which ends with it. What may be there longer
;; are what variables keep, what is returned, and what an older table has as a key. A table made where several rounds are open has to be dead in each.
(def DIES 1) (def OUTLASTS 2)        ; of the row that makes it
(room ALL-DEAD 8)                ; 0 if what a variable keeps isn't known
(def (fate pc) (+ (call-at pc) 8))
(closed (keeps f pc depth)
  (let (op (row-op pc))
    (if (or (= op O-CONST) (and (>= op lua-add) (<= op lua-bnot)) (among-ops op)) 0
      (= op O-MOVE)
      (if (> depth 3) (store8 ALL-DEAD 0 0)
        (rec go (i 0)
          (if (< i (fn-count f))
            (let (at (row-at (fn-rows f) i))
              (do (if (and (writes (row-op at)) (= (row-d at) (row-a pc))) (keeps f at (+ depth 1))) (go (+ i 1)))))))
      (and (is-call op) (not (runs pc))) 0
      (let (p (known-fact (int pc) ROW-GIVES)) (if p (if (or (<= (load8 p 16) BELOW-TAG) (> (being-in p) 0)) (reaches (being-in p))) (store8 ALL-DEAD 0 0))))))
(closed (keys-of-older pc n)
  (let (g (runs pc) at (call-at pc))
    (if (and (or (= g lua-set-index) (= g lua-field)) (or (<= (load8 at 24) 0) (some-of (load8 at 24) old?))) (if (> (load8 at 8) 0) (reaches (load8 at 8))))
    0))
(def (makes-dead pc n) (and (= (runs pc) lua-table) (not (old? (| K-TABLE (<< (int pc) 8))))))
(closed (told-fate pc n)
  (if (= (runs pc) lua-table) (let (at (fate pc)) (store8 at 0 (| (load8 at 0) (if (old? (| K-TABLE (<< (int pc) 8))) OUTLASTS DIES)))))
  0)
;; Each way out of the round names it, but for a `goto`.
(def (number-of-round f pc) (+ (fn-constants f) (* 8 (pool-place (last-put f (if (= (row-op pc) lua-floor) (row-a pc) (row-b pc)) pc)))))
(def (closes? f pc r) (and (= (row-op pc) lua-floor-back) (= (row-a pc) r)))
(closed (some-dead? n pc end id)
  (let (f (fn n) r (+ (row-d pc) 1))
    (do
      (store8 ALL-DEAD 0 1)
      (rec go (at pc)
        (if (< at end)
          (do (if (and (writes (row-op at)) (read-later? f (row-d at) (row-number f pc) (row-number f end))) (keeps f at 0))
              (if (= (row-op at) O-RET) (let (p (gives n)) (if (some? p) (reaches (being-in p)))))
              (if (and (closes? f at r) (!= (load8 (number-of-round f at) 0) id)) (store8 ALL-DEAD 0 0))
              (go (+ at (* ROW (row-width at)))))))
      (rec round (had -1)
        (reached-all)
        (row-of-round keys-of-older)
        (if (load8 REACH-COUNT 0) (round 0)))
      (and (load8 ALL-DEAD 0) (row-of-round makes-dead)))))
(def (named-anew f pc) (let (at (number-of-round f pc)) (store8 at 0 (| (load8 at 0) REGIONAL))))
(closed (in-region n pc end)
  (let (f (fn n) r (+ (row-d pc) 1))
    (rec go (at pc back 0)
      (if (not back)
        (let (last (and (closes? f at r) (> at end)))
          (do (if (or (closes? f at r) (and (= (row-op at) lua-floor) (= (row-d at) r))) (named-anew f at))
              (go (+ at (* ROW (row-width at))) last)))))))
(def (makes-other pc n) (and (makes-new pc n) (!= (runs pc) lua-table)))
(def (region-round n pc end id) (if (some-dead? n pc end id) (do (row-of-round told-fate) (in-region n pc end) 0) 0))
(closed (round-proved? n pc end id)
  (let (f (fn n))
    (do
      (store8 THIS-ROUND 0 (+ (stamp) 1)) (store8 THIS-ROUND 8 n) (store8 THIS-ROUND 16 pc) (store8 THIS-ROUND 24 end) (store8 THIS-ROUND 32 0) (store8 REACH-COUNT 0 0)
      (if (or (row-of-round follows) (not (row-of-round makes-new))) 0
        (do
          (rec go (i 0) (if (< i (inputs n)) (do (if (some? (gets n i)) (reaches (being-in (gets n i)))) (go (+ i 1)))))
          (reaches-one (closure-of n) 0)
          (rec go (k 0) (if (< k (fn-count f)) (let (at (row-at (fn-rows f) k))
            (if (not (u< (- at pc) (- end pc)))
              (let (p (known-fact at ROW-GIVES)) (if p (reaches (being-in p)))))
            (go (+ k 1)))))
          (row-of-round reaches-from)
          (reached-all)
          (if (or (row-of-round gives-away)
                  (rec go (at pc) (and (< at end) (or (stays-in at n) (go (+ at (* ROW (row-width at))))))))
            (region-round n pc end id)
            (row-of-round makes-other) 1
            (region-round n pc end id)))))))
;; The number of a round is a constant right before its first row.
(def (rounds-seen)
  (if (methods-known?)
    (do (each-row round-here 0) (each-row table-fate 0))))
;; Where nothing else holds, a table lies in the region.
(def (table-fate pc x n)
  (if (and (= (runs pc) lua-table) (= (load8 (fate pc) 0) DIES))
    (let (f (fn n) at (+ (fn-constants f) (* 8 (pool-place (last-put f (row-b pc) pc)))))
      (if (not (and JS (= (tag-of (loadv at 0)) T-MANY))) (do (need-block B-REGION) (store8 at 0 (| (load8 at 0) IN-REGION)))))))
;; It ends where its number is loaded again for the rows that close it.
(closed (round-here pc x n)
  (if (= (row-op pc) lua-mark)
    (let (id (load8 (+ (fn-constants (fn n)) (* 8 (pool-place (- pc ROW)))) 0)
          end (rec go (r pc) (if (and (= (row-op r) lua-free) (= (row-a r) (row-d pc))) (- r ROW) (go (+ r (* ROW (row-width r)))))))
      (let (ok (round-proved? n pc end id))
        (if ok (need-block B-ROUND))
        (store1 (+ ROUNDS id) 0 (| (load1 (+ ROUNDS id) 0) (if ok PROVED UNPROVED)))))))
