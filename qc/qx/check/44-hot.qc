(sig HOT-UNITS (-> () sym))
(define (HOT-UNITS) (quote qc/qx/check/hot/hot-units.js))
(define (INTERPRET) (-> () sym) "target/hot-units-interpret-lua-with-no-jit")
(define (interpreted rounds) (-> (int) (seq (or sym int))) (counting 0 "qc/qx/check/hot/interpret.lua" rounds))
(define (counting place file n) (-> (int str int) (seq (or sym int)))
  (counted (cat (list "counting-" (itos n) "-" (itos place)))
    (list (%symcat "./" (%symcat (INTERPRET) "/quench")) (%symcat "./" (%symcat (INTERPRET) "/lua.img")) "--no-jit"
      (cat (app (map (fn (_) "././././") (range 0 place)) (list "./" file))) (itos n))))
(define (place-interpreter!) (-> () (seq Ran))
  (match (run-one (list "mkdir" "-p" (INTERPRET)))
    ((Ran _ _ _ _ _)
     (run-all
       (map (fn (p) (list "ln" "-f" (%car p) (cat (list (INTERPRET) "/" (%cdr p)))))
         (zip (tested-run (quote lua)) (list "quench" "lua.img")))))))
(define FEW-ROUNDS 1000)
(define MANY-ROUNDS 3000)
(define (rounds-cost short long more) (-> (Ran Ran int) int)
  (if (if (passes? "ok" (outcome short)) (passes? "ok" (outcome long)) #f)
    (some-count (/ (%sub (number-after "Collected :" (err-of long)) (number-after "Collected :" (err-of short))) more))
    -1))
(define (paced-job file) (-> (str) (seq (or sym int)))
  (list (qx) (quote prof) (quote rounds) (quote --paced) (%symcat "qc/qx/check/hot/loops/" file)))
(define (loop-law file unit r) (-> (str int Ran) Law)
  (let ((name (%symcat (quote hot-units-round-) file)))
    (Law name
      (shrink-verdict name
        (if (ran? r)
          (let* ((t (err-of r)) (at (%find t " times, " 0)))
            (if (< at 0)
              at
              (some-count (/ (+ (int-in (one-in (%slice t (+ at 8) (%find t "." at)))) (- unit 1)) unit))))
          -1)))))
(define (COMPILED-UNITS) (-> () sym) (quote qc/qx/check/hot/compiled-units.js))
(define (PLACED) (-> () sym)
  (cat
    (list (find-valgrind)
      "out=$1; shift; d=$(mktemp -d /tmp/qx.XXXXXX); n=0; for a; do shift; if [ -f \"$a\" ]; then f=./$n.${a##*.}; [ \
       $n = 0 ] && f=./q; case $a in \"$0\"/*) f=${a#\"$0\"/}; mkdir -p $d/${f%/*};; esac; cp \"$a\" $d/$f; a=$f; \
       n=$((n+1)); fi; set -- \"$@\" \"$a\"; done; cd $d || exit 1; ncpu=$(nproc 2>/dev/null || sysctl -n hw.ncpu \
       2>/dev/null || echo 1); if command -v taskset >/dev/null 2>&1; then pin=\"taskset -c $(($$ % ncpu))\"; else \
       pin=\"\"; fi; "
      (clean-profile-env)
      "$pin \"$vg\" --tool=callgrind --callgrind-out-file=$out \"$@\"; r=$?; rm -r /tmp/qx.\"${d#/tmp/qx.}\"; exit \
       $r")))
(define (counted name run) (-> (sym (seq sym)) (seq (or sym int)))
  (app (list "sh" "-c" (PLACED) "." (count-file name)) run))
(define (count-file name) (-> (sym) sym) (cat (list (dir-of (qx)) "qx-" name ".cg")))
(define (count-said what r) (-> (str Ran) int)
  (if (passes? "ok" (outcome r)) (some-count (number-after what (err-of r))) -1))
(define (hot-laws name r) (-> (sym Ran) (seq Law))
  (map (fn (p) (let ((row (%symcat name (%car p)))) (Law row (shrink-verdict row (count-said (%cdr p) r)))))
    (quote (("-whole" . "Collected :") ("-asked" . "asked:") ("-kept" . "kept:")))))
(define FEW-COLLECTIONS 4)
(define MANY-COLLECTIONS 12)
(define PLACES 8)
(define (collected n) (-> (int) (seq (seq (or sym int))))
  (map (fn (place) (counting place "qc/qx/check/hot/collect.lua" n)) (range 0 PLACES)))
(define (heap-cost few many) (-> (Ran Ran) int) (rounds-cost few many (- MANY-COLLECTIONS FEW-COLLECTIONS)))
(define (least-cost few many least) (-> ((seq Ran) (seq Ran) int) int)
  (if (if (%null? few) #t (%null? many))
    least
    (least-cost (%cdr few) (%cdr many) (min-int least (heap-cost (%car few) (%car many))))))
(sig hot-units-laws (-> () (seq Law)))
(define (hot-units-laws)
  (if (hosts-have? (quote ("valgrind" "callgrind_control")))
    (hot-units-run-laws)
    (list (Law (quote hot-units-profiler) "host profiler required: valgrind and callgrind_control"))))
(define (hot-units-run-laws) (-> () (seq Law))
  (let* ((_ (place-interpreter!))
         (few (collected FEW-COLLECTIONS))
         (rs
           (run-all
             (app
               (list (list (qx) (quote run) (HOT-UNITS))
                 (counted "hot-units"
                   (app (linked-as (quote uncollected) (quote qx-plain-) (quote js) 2) (list (HOT-UNITS))))
                 (interpreted FEW-ROUNDS) (interpreted MANY-ROUNDS)
                 (counted "compiled-units"
                   (app (linked-as (quote uncollected) (quote qx-hot-) (quote js) 1) (list (COMPILED-UNITS))))
                 (paced-job "sum.lua") (paced-job "sum.js") (paced-job "moved.js"))
               (app few (collected MANY-COLLECTIONS)))))
         (heaps (drop rs 8)))
    (app (app (hot-laws (quote hot-units-run) (ran-nth rs 1)) (hot-laws (quote hot-units-compile) (ran-nth rs 4)))
      (list (Law (quote hot-units-runs) (if (passes? "ok" (outcome (ran-nth rs 0))) #t (outcome (ran-nth rs 0))))
        (Law (quote hot-units-collect)
          (shrink-verdict (quote hot-units-collect)
            (least-cost (take heaps (len few)) (drop heaps (len few))
              (heap-cost (ran-nth heaps 0) (ran-nth heaps (len few))))))
        (Law (quote hot-units-interpret)
          (shrink-verdict (quote hot-units-interpret)
            (rounds-cost (ran-nth rs 2) (ran-nth rs 3) (- MANY-ROUNDS FEW-ROUNDS))))
        (loop-law "sum.lua" 1 (ran-nth rs 5)) (loop-law "sum.js" 1 (ran-nth rs 6))
        (loop-law "moved.js" 1 (ran-nth rs 7))))))
