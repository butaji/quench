(sig facts-laws (-> () (seq Law)))
(define (STEPS) (quote ("count" "fields" "methods" "floats" "array" "joined" "closures" "sieve" "index")))
(define (facts-laws)
  (if (hosts-have? (quote ("valgrind" "vgdb")))
    (facts-run-laws)
    (list (Law (quote facts-profiler) "host profiler required: valgrind and vgdb"))))
(define (facts-run-laws) (-> () (seq Law))
  (let* ((ws (run-all (list (list (qx) "show" "warmed" "x.lua") (list (qx) "show" "warmed" "x.js"))))
         (ls (warmed-from "lua" (ran-nth ws 0)))
         (js (warmed-from "js" (ran-nth ws 1))))
    (let* ((rs
             (run-all
               (app (list (asked-job "lua" ls) (asked-job "js" js))
                 (%cons (list (qx) "show" "told" "qc/qx/check/facts/steps.qc")
                   (app (step-jobs "lua" ls) (step-jobs "js" js))))))
           (rounds
             (let ((gl (collector-of "lua")) (gj (collector-of "js")))
               (map (fn (l) (let ((gc (if (%eq? (%car l) "lua") gl gj))) (printed-cost (steps-file l) gc)))
                 (step-keys)))))
      (app
        (concat
          (list (list (early-end-law)) (asked-laws "lua" (told-in "lua" (ran-nth rs 0)))
            (asked-laws "js" (told-in "js" (ran-nth rs 1))) (asked-laws "qc" (told-by (ran-nth rs 2)))))
        (if (all? ran? rs) (pair-laws rounds) (list (Law (quote steps-run) (quote not-measured))))))))
(define (facts-file kind lang) (cat (list (dir-of (qx)) "qx-facts-" kind "-" lang ".img")))
(define (warmed-from lang made) (-> (sym Ran) (seq (seq int)))
  (if (ran? made)
    (let* ((ls (split-lines (bytes (out-of made))))
           (main (text-or-empty (%sys-read (tested lang))))
           (put
             (fn (kind i)
               (%sys-write (facts-file kind lang) (%symcat main (text-or-empty (%sys-read (text-at ls i))))))))
      (begin (put "plain" 0) (put "asked" 1) ls))
    (quote ())))
(define (steps-run kind lang ls args)
  (app (list (starter) (facts-file kind lang) (text-at ls 2) (%symcat "qc/qx/check/facts/steps." lang)) args))
(define (asked-job lang ls)
  (begin
    (%sys-write (facts-file "said" lang) "")
    (app (list "env" (%symcat "QX_ASKED=" (facts-file "said" lang))) (steps-run "asked" lang ls (quote ())))))
(define (told-in lang r)
  (if (ran? r) (all-kids (%sys-parse (text-or-empty (%sys-read (facts-file "said" lang))))) (quote ())))
(define (told-by r) (if (ran? r) (all-kids (%sys-parse (out-of r))) (quote ())))
(define (asked-laws lang units)
  (let* ((costs (round-costs units))
         (none (%null? costs))
         (kinds (map (fn (c) (/ c 1000000)) costs))
         (tests (map (fn (c) (%rem (/ c 1000) 1000)) costs))
         (again (map (fn (c) (%rem c 1000)) costs)))
    (begin
      (say
        (list lang ": the best round of " (itos (len costs)) " loops asks " (itos (total kinds)) " kinds in "
          (itos (total tests)) " tests, " (itos (total again)) " of them with a known answer\n"))
      (list (asked-law lang units (if none -1 (most again))) (round-law lang "kinds" (if none -1 (most kinds)))
        (round-law lang "tests" (if none -1 (most tests)))))))
(define (total ns) (-> ((seq int)) int) (fold (fn (n got) (+ n got)) 0 ns))
(define (most ns) (-> ((seq int)) int) (fold (fn (n got) (if (< got n) n got)) 0 ns))
(define (round-costs units) (-> ((seq data)) (seq int))
  (concat-map (fn (u) (map (fn (e) (int-or-0 (kid e 1))) (all-kids (kid u 0)))) units))
(define (round-law lang what n) (let ((name (cat (list "facts-" what "-" lang)))) (Law name (shrink-verdict name n))))
(define (asked-law lang units n)
  (let* ((name (%symcat "facts-asked-" lang))
         (places (concat (map (fn (u) (kids-from u 2)) units)))
         (v (shrink-verdict name n)))
    (begin
      (if (%eq? v #t) 0 (each (fn (p) (say (list lang " asks again: " (%sys-show p) "\n"))) places))
      (Law name v))))
(define (step-keys) (concat (map (fn (lang) (map (fn (s) (list lang s)) (STEPS))) (list "lua" "js"))))
(define (steps-file key) (cat (list (facts-file "cost" (%car key)) "-" (kid-text key 1))))
(define (step-jobs lang ls)
  (map
    (fn (key)
      (app (list "timeout" "120" "sh" "-c" (ONE-ROUND-SH) (steps-file key)) (steps-run "plain" lang ls (%cdr key))))
    (keep (fn (key) (%eq? (%car key) lang)) (step-keys))))
(define (early-end-law) (-> () Law)
  (match
    (ran-nth
      (run-within
        (list
          (list "sh" "-c" (ONE-ROUND-SH) (steps-file (%cons "early" (quote ("end")))) "sh" "-c"
            "echo no such name >&2; exit 1"))
        20000)
      0)
    ((Ran status _ _ err _)
     (Law (quote early-end)
       (if (if (= status 1) (<= 0 (%find err "no such name" 0)) #f)
         #t
         (cat
           (list "a program that ends before its round is waited for, or its error is lost: status " (itos status) " "
             err)))))))
(define (ONE-ROUND-SH) (-> () sym)
  (cat
    (list (find-valgrind)
      "db=$(command -v vgdb) || { echo \"facts requires valgrind and vgdb\" >&2; exit 1; }\nexport vg\no=$0; rm -f \
       \"$o\" \"$o\".*; mkfifo \"$o.on\" || exit 1\n(sh -c 'echo $$ > \"$0.pid\"; exec "
      (clean-profile-env)
      "\"$vg\" --smc-check=all --tool=callgrind --instr-atstart=no \"--callgrind-out-file=$0\" \"$@\" \"$0.on\"' \
       \"$o\" \"$@\"; r=$?; until [ -e \"$o.met\" ]; do : <> \"$o.on\"; sleep 0.05; done; exit $r) & p=$!\nexec 3> \
       \"$o.on\"; : > \"$o.met\"; env -i timeout 60 \"$db\" --pid=$(cat \"$o.pid\") instrumentation on > /dev/null 2> \
       \"$o.said\"; v=$?; exec 3>&-\nwhile kill -0 $p 2>/dev/null; do : <> \"$o.on\"; sleep 0.05; done\nwait $p && [ \
       $v = 0 ] || { cat \"$o.said\" >&2; exit 1; }")))
(define (pair-laws costs)
  (let* ((rows (per-round costs)) (n (len (STEPS))))
    (begin (say-ratios (STEPS) (take rows n) (drop rows n)) (step-rows (STEPS) (take rows n) (drop rows n)))))
(define (per-round costs) (map (fn (c) (if (< c 1) -1 (/ c 100000))) costs))
(define (say-ratios names ls js)
  (if (if (pair? names) (if (pair? ls) (pair? js) #f) #f)
    (begin
      (say
        (list "step " (%car names) ": Lua " (itos (%car ls)) ", JS " (itos (%car js)) " instructions a round, JS at "
          (itos (/ (* 100 (%car js)) (if (< (%car ls) 1) 1 (%car ls)))) "% of Lua\n"))
      (say-ratios (%cdr names) (%cdr ls) (%cdr js)))
    0))
(define (step-rows names ls js)
  (if (if (pair? names) (if (pair? ls) (pair? js) #f) #f)
    (let ((row
            (fn (lang n)
              (let ((name (cat (list "facts-" lang "-" (%car names))))) (Law name (shrink-verdict name n))))))
      (%cons (row "lua" (%car ls)) (%cons (row "js" (%car js)) (step-rows (%cdr names) (%cdr ls) (%cdr js)))))
    (quote ())))
(define (REFILL) (quote (" heap-refill" " heap-made" " kq.refill" " seg-room-shut" " kq.apply1" " gc-")))
(define (collector-of lang)
  (let ((t (text-or-empty (%sys-read (%symcat (tested lang) ".map")))))
    (tbl-set-of (fold (fn (name got) (places-of t name 0 got)) (quote ()) (REFILL)))))
(define (places-of t name i got) (-> (sym sym int (seq sym)) (seq sym))
  (let ((at (%find t name i))) (if (< at 12) got (places-of t name (+ at 1) (%cons (%slice t (- at 12) at) got)))))
(define (printed-cost path gc)
  (let ((t (text-or-empty (%sys-read path)))) (cost-walk t gc (tbl-new 8) 0 (printed-object t 0) #f #f #f 0)))
(define (printed-object t i) (-> (sym int) int)
  (let ((at (%find t ") ???\n" i)))
    (if (< at 0)
      -1
      (let ((from (back-to t at 40)))
        (if (= (%symbyte t (- from 2)) 61)
          (if (= (%symbyte t (- from 3)) 98) (digits-value t from at 0) (printed-object t (+ at 1)))
          -1)))))
(define (back-to t i c) (-> (sym int int) int) (if (= (%symbyte t (- i 1)) c) i (back-to t (- i 1) c)))
(define (cost-walk t gc known i id mine? called? idle? sum)
  (fills known)
  (let ((end (%find t "\n" i)) (c (%symbyte t i)))
    (cond
      ((< end 0) sum)
      ((if (= c 111) (= (%symbyte t (+ i 2)) 61) #f)
       (cost-walk t gc known (+ end 1) id (= (digits-value t (+ i 4) (+ (+ i 4) (digits-in t (+ i 4) 0)) 0) id) called?
         idle? sum))
      ((if (= c 102) (= (%symbyte t (+ i 1)) 110) #f)
       (cost-walk t gc known (+ end 1) id mine? called? (collector-fn? t gc known (+ i 3) end) sum))
      ((if (= c 99) (= (%symbyte t (+ i 1)) 102) #f)
       (let ((_ (collector-fn? t gc known (+ i 4) end))) (cost-walk t gc known (+ end 1) id mine? called? idle? sum)))
      ((if (= c 99) (= (%symbyte t (+ i 1)) 97) #f) (cost-walk t gc known (+ end 1) id mine? #t idle? sum))
      ((if (digit? c) #t (if (= c 43) #t (if (= c 45) #t (= c 42))))
       (cost-walk t gc known (+ end 1) id mine? #f idle?
         (if (if mine? (if called? #f (not idle?)) #f)
           (+ sum (let ((at (+ 1 (%find t " " i)))) (digits-value t at (+ at (digits-in t at 0)) 0)))
           sum)))
      (else (cost-walk t gc known (+ end 1) id mine? called? idle? sum)))))
(define (collector-fn? t gc known i end)
  (fills known)
  (let* ((close (%find t ")" i)) (id (%slice t (+ i 1) close)))
    (if (< (+ close 19) end)
      (let ((yes (tbl-has? gc (%slice t (+ close 8) (+ close 20)))))
        (if yes (begin (tbl-put! known id #t) #t) (tbl-has? known id)))
      (tbl-has? known id))))
