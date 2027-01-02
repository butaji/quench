;; A LARGE HEAP stays where it is: what is alive is marked, and then moves down over what is dead, in its order. So it never needs room for a copy.
;; For each LINE of 64 words 16 bytes: a bit for each word that is alive, and where the first of them goes. Behind those lie the objects that are still to be
;; looked at, as the walk that goes up has passed them.
(def SLIDES-FROM (<< 7 17))   ; here two copies side by side would be the largest that the heap ever is
(room SLIDE 56)     ; the first object, how far all go, the lines, where the walk is, the next object to look at, how far nothing moves, where those to be looked at begin
(def (slide-lines) (load8 SLIDE 16))
(def (line-of off) (+ (slide-lines) (& (>> off 5) -16)))
(def (bit-in off) (& (>> off 3) 63))
;; How many bits of w are set.
(def (bits-set w)
  (let (w (- w (& (>>> w 1) 0x5555555555555555)) w (+ (& w 0x3333333333333333) (& (>>> w 2) 0x3333333333333333)) w (& (+ w (>>> w 4)) 0x0f0f0f0f0f0f0f0f))
    (>>> (* w 0x0101010101010101) 56)))
(def (alive? off) (& (>> (load8 (line-of off) 0) (bit-in off)) 1))
(def (low-bits n) (- (<< 1 n) 1))
;; The word at AT leads OFF into what moves: that is alive, or, in the second walk (RENEWS), the word gets the new place. TAG is the rest of it.
(def (place-met renews at off tag)
  (if renews (if (>= off (load8 SLIDE 40)) (store8 at 0 (| tag (gone-to off)))) (not (alive? off)) (alive-now off)))
(def (value-met renews at from size)
  (let (off (- (load8 at 0) from)) (if (u< off size) (place-met renews at off 0))))
;; The same where a list may stand with its tag.
(def (tagged-met renews at from size)
  (let (w (load8 at 0) off (- (& w LOW-48) from))
    (if (and (u< off size) (case (>> w TAG) (0 T-MANY) 1 0)) (place-met renews at off (& w (<< -1 TAG))))))
(def (values-met renews at end from size) (rec go (at at) (if (< at end) (do (value-met renews at from size) (go (+ at 8))))))
(def (tagged-all-met renews at end from size) (rec go (at at) (if (< at end) (do (tagged-met renews at from size) (go (+ at 8))))))
;; WHAT AN OBJECT HOLDS: the words from VALUES-AT to VALUES-TO behind its header may lead somewhere.
(def (first-of h) (& (>> h 8) 255))
(def (short-table? h) (and (block-on B-COMPACT) (= (& h 255) K-TABLE) (& (first-of h) COMPACT)))
(def (long-table? h) (and (= (& h 255) K-TABLE) (not (and (block-on B-COMPACT) (& (first-of h) COMPACT)))))
(def (listed? h) (and (block-on B-SAVED-LIST) (= (& h 255) K-LISTED)))
(def (values-at h)
  (if (long-table? h) 16 (or (short-table? h) (>= (first-of h) NUMBERS)) 8 (listed? h) 16 (* 8 (first-of h))))
(def (values-to h)
  (let (first (first-of h) n (header-size h))
    (if (short-table? h) (if (block-on B-SCAN-COMPACT) (if (block-on B-SUFFIX) (- n (* 8 (- first COMPACT))) n) 8)
        (= first PLAIN) 0
        (and (block-on B-PLAIN-LIST) (= first NUMBERS) (long-table? h)) 24
        (> first NUMBERS) (- n (* 8 (- first NUMBERS)))
        n)))
(def (object-met renews q h from size)
  (if (= (& h (| 255 (<< (| COMPACT NUMBERS) 8))) K-TABLE)   ; the usual table, asked for once
    (do (tagged-met renews (+ q 8) from size) (values-met renews (+ q 16) (+ q (header-size h)) from size))
    (do (if (long-table? h) (tagged-met renews (+ q 8) from size))
      (if (listed? h) (tagged-all-met renews (+ q 16) (+ q (header-size h)) from size) (values-met renews (+ q (values-at h)) (+ q (values-to h)) from size)))))
;; The two walks, each in code of its own. rt/weak.qc has a third: a first walk that knows weak tables.
(closed (object-mark q h from size) (object-met 0 q h from size))
(closed (object-renew q h from size) (object-met 1 q h from size))
(def (looked-over walk q h from size)
  (if (= (& h 0xff00) (<< PLAIN 8)) 0
    (= walk 0) (object-mark q h from size)
    (= walk 1) (object-renew q h from size)
    (call walk q h from size)))   ; a text leads nowhere
;; Moves an object down. The one behind it may begin right where this one ended, so no word too much.
(def (moved-down q to n)
  (rec go (at 0) (if (<= (+ at 32) n) (do (copy-four (+ to at) (+ q at)) (go (+ at 32))) (rec rest (at at) (if (< at n) (do (store8 (+ to at) 0 (load8 (+ q at) 0)) (rest (+ at 8))))))))
(closed (alive-now off)
  ;; All words of what is alive have their bit, also those of a list that lies in its table.
  (if (alive? off) 0
    (let (h (load8 (+ (load8 SLIDE 0) off) 0) off (if (lies-in-table? h) (- off (<< (& (>> h 8) 255) 3)) off) line (line-of off) b (bit-in off))
      (let (n (>> (if (lies-in-table? h) (size-of (val (+ (load8 SLIDE 0) off))) (header-size h)) 3))
        (do (if (<= (+ b n) 63) (store8 line 0 (| (load8 line 0) (<< (low-bits n) b)))
              (do (large-seen (<< n 3)) (store8 line 0 (| (load8 line 0) (<< -1 b)))
                  (rec go (line (+ line 16) n (- (+ b n) 64)) (if (>= n 64) (do (store8 line 0 -1) (go (+ line 16) (- n 64))) (store8 line 0 (| (load8 line 0) (low-bits n)))))))
            (if (< off (load8 SLIDE 24)) (let (top (load8 SLIDE 32)) (do (store8 top 0 off) (store8 SLIDE 32 (+ top 8))))) 0)))))
;; The next word from OFF on that is alive, or a place behind all.
(closed (next-alive off)
  (rec go (off off)
    (if (>= off (load8 SLIDE 8)) off
      (let (w (& (load8 (line-of off) 0) (<< -1 (bit-in off))))
        (if w (+ (& off -512) (<< (ctz w) 3)) (go (+ (& off -512) 512)))))))
(def (alive-from off) (if (and (< off (load8 SLIDE 8)) (alive? off)) off (next-alive off)))
(def (gone-to off) (let (line (line-of off)) (+ (load8 line 8) (<< (bits-set (& (load8 line 0) (low-bits (bit-in off)))) 3))))
(def (drained walk from size)
  (rec go () (let (top (load8 SLIDE 32)) (if (!= top (load8 SLIDE 48)) (let (p (+ from (load8 top -8))) (do (store8 SLIDE 32 (- top 8)) (looked-over walk p (load8 p 0) from size) (go)))))))
;; The same for what belongs to compact tables (rt/table.qc, AFAR). Gives 1 if somebody was news.
(rare (afar-met from size)
  (rec go (i 0 news 0)
    (if (< i (load8 AFAR 8))
      (let (p (afar-pair i) t (- (load8 p 0) from) o (- (load8 p 8) from))
        (if (and (u< o size) (not (alive? o)) (or (not (u< t size)) (alive? t))) (do (alive-now o) (go (+ i 1) 1)) (go (+ i 1) news)))
      news)))
(def (any-afar?) (and (block-on B-AFAR) (!= (load8 AFAR 8) 0)))
(rare (afar-marked from size)
  (if (any-afar?)
    (do (store8 SLIDE 24 size)
        (rec go () (if (afar-met from size) (do (drained 0 from size) (go))))
        (afar-left from size 1))))
(rare (afar-renewed from size)
  (if (any-afar?) (do (values-met 1 (afar-pair 0) (afar-pair (load8 AFAR 8)) from size) (afar-indexed))))
(closed (mark-all walk from size)
  (rec go (off 0)
    (let (off (alive-from off))
      (if (< off size)
        (let (h (load8 (+ from off) 0))
          (do (store8 SLIDE 24 off) (looked-over walk (+ from off) h from size) (drained walk from size)
              (go (+ off (header-size h)))))))))
;; What is dead right before the first that moves may be cut by it. So it becomes one piece without values: who goes from object to object steps over it.
(closed (slide-all from size)
  (let (fixed (load8 SLIDE 40))
    (rec go (behind 0 to (+ from fixed))
      (let (off (alive-from behind) q (+ from off))
        (do (if (and (< behind fixed) (>= off fixed)) (store8 (+ from behind) 0 (header K-BYTES PLAIN (- fixed behind))))
            (if (>= off size) to
              (let (h (load8 q 0) n (header-size h) stays (< off fixed) at (if stays q to))
                (do (if (not stays) (moved-down q to n))
                    (looked-over 1 at h from size)
                    (go (+ off n) (if stays (max to (+ q n)) (+ to n)))))))))))
(def (roots-met renew walk from size)
  (tagged-all-met renew ROOTS (+ ROOTS (root-bytes)) from size) (tagged-all-met renew (load8 HEAP 32) (vals) from size)
  (tagged-all-met renew CELL-VALUES (nth CELL-VALUES (load8 CELL-COUNT 0)) from size)
  (rec go (r (load8 MORE-ROOTS 8)) (if (< r (load8 MORE-ROOTS 16)) (do (tagged-all-met renew (load8 r 0) (load8 r 8) from size) (go (+ r 16)))))
  (rec go (q (load8 HEAP 72)) (if (< q (load8 HEAP 80)) (let (h (load8 q 0)) (do (looked-over walk q h from size) (go (+ q (header-size h))))))))
;; All from FROM to END. Gives the end of what is alive. The first objects stay where they are, as far as little between them is dead.
(closed (slid from end)
  (let (size (- end from) lines (* 16 (+ (>> size 9) 1)) bytes (+ lines size) at (map-room bytes))
    (do (left-over 0 (vals))
        (store8 SLIDE 0 from) (store8 SLIDE 8 size) (store8 SLIDE 16 at) (store8 SLIDE 24 0) (store8 SLIDE 32 (+ at lines)) (store8 SLIDE 48 (+ at lines))
        (roots-met 0 0 from size) (mark-all 0 from size) (afar-marked from size)
        (let (end (rec go (line at off 0 alive 0 to from)
                    (if (< line (+ at lines))
                      (let (stay (<= (- off alive) (>> off 3)) to (if stay (+ from off) to) n (<< (bits-set (load8 line 0)) 3))
                        (do (if stay (store8 SLIDE 40 off)) (store8 line 8 to) (go (+ line 16) (+ off 512) (+ alive n) (+ to n))))
                      (<= (- size (load8 SLIDE 40)) 512) end
                      (do (roots-met 1 1 from size) (afar-renewed from size) (slide-all from size)))))
          (do (sys 11 at bytes) end)))))
