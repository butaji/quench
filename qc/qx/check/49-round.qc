(data Row (Row (word sym) (reads sym) (limits sym)))
(data Due (Due (word sym) (key sym) (tried int)))
(define (ROUND-DIR) (quote target/qx-rounds/))
(define (row-words w) (-> (sym) (seq sym))
  (case w
    ((programs) (quote (all lua54 laws heap lua-heap wasm wast)))
    ((test262) (quote (test262 --list "tests/push-262.txt")))
    ((law-rest) (quote (law all rest)))
    (else (list w))))
(define (row-due r) (-> (Row) Due)
  (match r
    ((Row w reads lims)
     (Due w
       (row-key w lims (READS reads)
         (if (%eq? reads (quote everything)) (quote (main)) (list (%symcat (quote |chosen-|) w))))
       (case w ((compiler-lua compiler-js compiler-mix) 0) (else (changed-at (%symcat (ROUND-DIR) w))))))))
(define (round-picked? ws r) (-> ((seq sym) Row) bool) (if (%null? ws) #t (match r ((Row w _ _) (mem? w ws)))))
(define (longest-ago ds) (-> ((seq Due)) (seq Due))
  (map (fn (p) (%cdr p)) (sort-keyed (map (fn (d) (match d ((Due _ _ t) (%cons (- 0 t) d)))) ds))))
(define (ROUND-SH) (-> () sym)
  "left=$(( $1 - $(date +%s) )); unset QX_ROUND_END; [ $left -gt 5 ] || exit 125; shift; ( sleep $(( left - 1 )); ps \
   -eo pgid=,etime=,args= | awk -v g=$$ '$1 == g && /by.quench/ && !/ check |qx-image.program/ { t = $2; sec = 0; if \
   (split(t, d, \"-\") == 2) { sec = d[1] * 86400; t = d[2] } m = split(t, b, \":\"); hms = 0; for (j = 1; j <= m; \
   j++) hms = hms * 60 + b[j]; sec += hms; s = \"\"; for (i = 3; i <= NF; i++) if ($i == \"show\" || $i == \"prof\") { \
   for (; i <= NF; i++) s = s \" \" $i } if (s == \"\") { n = split($4, a, \"/\"); s = \" \" a[n] } print \"  at work \
   for \" sec \" s:\" s }' >&2 ) & exec timeout -k 1 $left \"$@\"")
(define (round-job end d) (-> (int Due) (seq (or sym int)))
  (match d ((Due w _ _) (app (list "sh" "-c" (ROUND-SH) "round" (itos end) (qx) (quote check)) (row-words w)))))
(define (stopped-late? r) (-> (Ran) bool) (case (status-of r) ((124 137 -1) #t) (else #f)))
(define (row-state d r) (-> (Due Ran) sym)
  (cond
    ((ran? r) "passed")
    ((= (status-of r) 125) "waiting")
    ((not (stopped-late? r)) "failed")
    ((< (ms-of r) 45000) "waiting")
    (else "too-slow")))
(define (failed-lines t) (-> (sym) sym)
  (cat
    (map (fn (l) (cat (list "  " (%slice (text l) 0 (if (< (len l) 300) (len l) 300)) "\n")))
      (keep (fn (l) (has-text? " FAIL" (text l))) (split-lines (bytes t))))))
(define (row-told state r) (-> (sym Ran) sym)
  (case state
    ((failed) (let ((f (failed-lines (out-of r)))) (if (%eq? f "") (%symcat "  " (%symcat (outcome r) "\n")) f)))
    ((too-slow) (err-of r))
    (else "")))
(define (state-since state was at) (-> (sym sym sym) sym)
  (let ((head (%symcat state " since ")))
    (if (prefix? (bytes head) (bytes was)) (text-before "\n" was) (%symcat head at))))
(define (row-ended at d r) (-> (sym Due Ran) (pair sym sym))
  (match d
    ((Due w k _)
     (let* ((state (row-state d r)) (told (row-told state r)) (file (%symcat (ROUND-DIR) w)))
       (begin
         (if (%eq? state "passed") (passed! k) 0)
         (if (= (status-of r) 125)
           0
           (if (wrote? file (cat (list (state-since state (text-or-empty (%sys-read file)) at) "\n" told))) 0 0))
         (if (= (status-of r) 125) 0 (say (list "row " w " " state " " (itos (ms-of r)) " ms\n" told)))
         (%cons state w))))))
(define (round-ends ends state) (-> ((seq (pair sym sym)) sym) (seq sym))
  (map (fn (p) (%cdr p)) (keep (fn (p) (%eq? (%car p) state)) ends)))
(define (round-main ws) (-> ((seq sym)) int)
  (let* ((latest (/ (+ (%sys-clock) 56000) 1000))
         (end (min-int latest (number-or (%sys-env "QX_ROUND_END") latest)))
         (at (text-or (text-nth ws 0) "here"))
         (_ (run-one (list "mkdir" "-p" (ROUND-DIR))))
         (due
           (longest-ago
             (keep (fn (d) (match d ((Due _ k _) (unseen? k))))
               (map row-due (keep (fn (r) (round-picked? (drop ws 1) r)) (ROWS))))))
         (ends (map2 (fn (d r) (row-ended at d r)) due (run-all (map (fn (d) (round-job end d)) due))))
         (some
           (fn (state)
             (let ((ns (round-ends ends state)))
               (if (%null? ns) "" (cat (list "; " (itos (len ns)) " " state ": " (cat (between ns " "))))))))
         (bad (+ (len (round-ends ends "failed")) (len (round-ends ends "too-slow")))))
    (begin
      (say
        (list "round: " (itos (len due)) " rows without a result on this tree" (some "passed") (some "failed")
          (some "too-slow") (some "waiting") "\n"))
      (if (= bad 0) 0 1))))
