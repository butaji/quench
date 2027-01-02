(use "core/run.qc")
(use "mix/mix.qc")
(use "print/print.qc")
(use "mix/lanes.qc")

;; P3: bind mix to itself; project-with applies the resulting generator to any interpreter and program.
(def (generator) (let (m (fn mix)) (mix m (int m))))
(def (project-with gen interpreter program) (apply-one (apply-one gen (int interpreter)) program))
(def (project interpreter program) (project-with (generator) interpreter program))

;; Only the machine code outlives the temporary functions.
(def (compile interpreter program)
  (let (mark (made)) (store8 WILL-OPEN 0 1) (printed (not-too-long (mix interpreter (int program))) program mark)))
;; Who may give up does so where printing would take longer than the code saves.
(def (not-too-long body) (if (and (load8 GIVES-UP 0) (> (fn-count (fn body)) MOST-MIXED)) (throw (val 0)) body))
;; The code that WAY makes of N, or 0: it takes more than there is for one function. Then nothing is left of it, and the program goes on without.
(def (code-or-none way n m)
  (let (code (do (gives-up! m) (int (catch way (val n))))) (do (gives-up! 0) (if (not code) (do (mix-given-up) (store8 REPLACED 0 0) (compiler-away) (forgotten m))) code)))
;; Function N of the user, now f, passes itself and already-compiled callees nothing they don't read. Not where other code may take its place.
(def (unread-unpassed f n)
  (let (own-mask (rec m (k 0 acc 0) (if (= k (min (fn-params f) 8)) acc (m (+ k 1) (| acc (if (= (fact-uses (+ (fn-facts f) (* k FACT))) 0) (<< 1 k) 0))))))
    (if (!= (load1 UNREAD-ARGS n) own-mask) (store1 UNREAD-ARGS n own-mask))
    (strip-unread-in (fn-rows f) (fn-count f) n (plainer n) own-mask)))
(given BEFORE-PRINT 8)    ; what a language does with the rows right before they are printed, or 0
(def (printed body program mark)
  (let (open (function) opened (do (store8 REPLACED 0 (fn-rows (fn body))) (forms-opened body (fn open))))
    (store8 REPLACED 0 0)
    (if (and program (= (fact-uses (fn-facts (fn open))) 0)) (user-note program SELFLESS))
    (if (and program (not (gets-code? program))) (unread-unpassed (fn open) (/ (- program (functions)) FN)))
    ;; Only native instructions have local lane labels. LLVM vectorizes the scalar rows.
    (if (and (> LANES 1) (not (load8 IR-OUT 0))) (laned (fn open)))
    (if (load8 BEFORE-PRINT 0) (call (load8 BEFORE-PRINT 0) (fn open)))
    (compiler-away)   ; what mixes isn't needed while this is printed
    (print-from open opened program (made))
    (if (> LANES 1) (store8 LANED 8 0))
    (let (code (fn-code (fn open)))
      (forgotten mark)
      code)))
;; The way into function m for those who don't know that it gets plain numbers.
(def (door m)
  (let (mark (made) w (function) f (fn w) n (fn-params (fn m)) args (space (* 8 (+ n 3))))
    (start) (store2 f FN-ARITY n)
    (rec go (i 0) (if (< i n) (do (register VAL) (go (+ i 1)))))
    (rec go (i 0) (if (< i n) (do (store8 (+ args (* 8 i)) 0 (let (k (fact-kind (+ (fn-facts (fn m)) (* i FACT)))) (if (= k VAL) i (let (d (register k)) (do (put (+ (form-for k) 2) d i 0) d))))) (go (+ i 1)))))
    (let (d (register VAL))
      (put 9 d m n)
      (put-args args n)
      (put 8 0 d 0))
    (finish f 0)
    (printed w 0 mark)))
(def (invoke (pc place) at g n live (x val)) val
  (let (p (+ pc ROW) y (nth-arg at (row-a p) 1 n) z (nth-arg at (row-b p) 2 n))
    (if (<= n 3) (if (and live (remembers? g)) (called-at pc g x y z (val 0) (val 0) (val 0)) (val (call g x y z)))
      (let (p (+ p ROW) u (nth-arg at (row-d p) 3 n) v (nth-arg at (row-a p) 4 n) w (nth-arg at (row-b p) 5 n))
        (if (<= n 6) (if (and live (remembers? g)) (called-at pc g x y z u v w) (val (call g x y z u v w)))
          (let (p (+ p ROW))
            (val (call g x y z u v w (nth-arg at (row-d p) 6 n) (nth-arg at (row-a p) 7 n)))))))))
