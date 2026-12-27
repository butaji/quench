(define (qx) (%car (%sys-args)))
(define (starter) (%symcat (dir-of (qx)) "qx-by/by.quench"))
(define (BIN) (%symcat (dir-of (qx)) (quote qx-check-quench)))
(define (ran? r) (match r ((Ran status _ _ _ _) (= status 0))))
(define (language-job step lang) (-> (sym sym) (seq sym)) (list (qx) (quote show) step (%symcat "x." lang)))
(define (image-job-for lang) (language-job (quote image) lang))
(define (tested-image r) (-> (Ran) sym)
  (if (ran? r) (last-text (out-of r)) (begin (say (list (quote "no image to test: ") (err-of r))) (%exit 1))))
(define (tested lang) (tested-image (run-one (image-job-for lang))))
(define (tested-run lang) (list (starter) (tested lang)))
(define (run-with-lua! jobs) (-> ((seq (seq (or sym int)))) (seq Ran))
  (let* ((batch (run-all (%cons (image-job-for (quote lua)) jobs)))
         (lua (tested-image (ran-nth batch 0)))
         (built (pack! (BIN) (starter) (list (list (quote "lua") lua)))))
    (if (%eq? built 0) (drop batch 1) (begin (say (list (quote build:) (sp) built)) (%exit 1)))))
(define (dir-of p)
  (let cut ((r (rev (bytes p)))) (if (%null? r) "" (if (= (%car r) 47) (text (rev r)) (cut (%cdr r))))))
(define (job tier kind file args) (-> (sym sym sym (seq (or sym int))) (seq (or sym int)))
  (case tier
    ((bin) (app (list (BIN) file) args))
    ((run) (app (list (qx) (quote show) (quote value)) (%cons (if (%eq? kind (quote laws)) (with-lib file) file) args)))
    (else (app (list (qx) (quote show) tier file) args))))
(define (program? lang) (mem? lang (quote (lua wasm))))
(define (with-lib f)
  (let ((t (tmp (base-name f))))
    (begin (%sys-write t (cat (map (fn (l) (text-or-empty (%sys-read l))) (app (LIB) (list f))))) t)))
(define (outcome r)
  (match r
    ((Ran status ms out err _)
     (cond
       ((= status 0) out)
       ((= status -1) (%symcat (quote killed-hung-after-ms-) (itos ms)))
       ((= (%byte-len err) 0) (cat (list "error:exit " status " " (last-text out))))
       (else (%symcat (quote error:) (%slice err 0 (said-end err 0))))))))
(define (crashed? r)
  (match r ((Ran status _ _ err _) (cond ((= status 0) #f) ((= status -1) #t) (else (= (%byte-len err) 0))))))
(define (said-end s i) (-> (sym int) int)
  (let ((at (%find s "\n" i)))
    (cond
      ((%lt at 0) (%byte-len s))
      ((if (%lt i at) (%eq (%symbyte s (%sub at 1)) 58) #f) (said-end s (%add at 1)))
      (else at))))
(define (last-text t) (final-line (split-lines (bytes t)) "no output"))
(define (final-line ls found)
  (if (%null? ls) found (final-line (%cdr ls) (if (%null? (%car ls)) found (text (%car ls))))))
(define (run-all js) (run-within js (HANG-MS)))
(define (run-within js ms) (-> ((seq (seq (or sym int))) int) (seq Ran)) (spawn js ms))
(define (run-one j) (-> ((seq (or sym int))) Ran)
  (let ((rs (run-all (list j)))) (if (%null? rs) (begin (say (list "a job did not start")) (%exit 1)) (%car rs))))
(define (run-jobs js) (-> ((seq (seq (or sym int)))) (seq sym)) (map outcome (run-all js)))
(define (ran-nth rs i) (if (%null? rs) (Ran -1 0 "" "" 0) (if (= i 0) (%car rs) (ran-nth (%cdr rs) (- i 1)))))
(define (tree-tmp name)
  (cat (list "/tmp/qx-check-" (itos (%hash (%sys-show (%cons (qx) (WORDS))))) "-" (process-number) "-" name)))
(define (tmp name) (tree-tmp (%symcat name (quote .qc))))
(define (run-term name t) (let ((f (tmp name))) (%sys-write f (%sys-show t)) (job (quote run) (quote qc) f (quote ()))))
(define WORD-LIST (map (fn (a) (%sys-text a)) (%cdr (%sys-args))))
(define (WORDS) WORD-LIST)
(define PICKS (keep (fn (w) (not (%eq? w (quote all)))) WORD-LIST))
(define (picked? corpus tier) (if (%null? PICKS) #t (if (mem? corpus PICKS) #t (mem? tier PICKS))))
(define (cells-of row)
  (match row
    ((Corpus name _ _ _ _ tiers _ _ _)
     (map
       (fn (tier)
         (let ((run
                 (if (tested? row tier)
                   (app (tested-run (lang-of-row row)) (if (%eq? tier (quote plain)) (quote ("--no-jit")) (quote ())))
                   (quote ()))))
           (Cell name tier (map (fn (f) (Case f (want-of row f) (job-in row tier f run))) (files row)))))
       (keep (fn (tier) (picked? name tier)) tiers)))))
(define (job-in row tier f run)
  (match row
    ((Corpus _ dir lang _ _ _ args chunk _)
     (cond
       ((not (%null? chunk))
        (kept-run dir "." (app run (app (list (quote -e) chunk (%slice f (%byte-len dir) (%byte-len f))) args))))
       ((tested? row tier) (kept-run "./" dir (app run (%cons f args))))
       ((%eq? tier (quote bin)) (kept-run "./" dir (job tier lang f args)))
       (else (job tier lang f args))))))
(define (lang-of-row row) (match row ((Corpus _ _ lang _ _ _ _ _ _) lang)))
(define (tested? row tier)
  (match row
    ((Corpus _ _ lang _ _ _ _ chunk _) (if (%null? chunk) (case tier ((run plain) (program? lang)) (else #f)) #t))))
(define (CELLS) (concat-map cells-of (CORPORA)))
(define (hosts-have? tools) (-> ((seq sym)) bool) (all? host-has? tools))
(define (SH-SHA bits) (-> (int) sym)
  (cat
    (list "if command -v sha" bits "sum >/dev/null 2>&1; then H" bits "=sha" bits "sum; else H" bits "='shasum -a " bits
      "'; fi")))
(define (sh-sed-file expr file) (-> (sym sym) sym)
  (cat (list "sed '" expr "' " file " > " file ".tmp && mv " file ".tmp " file)))
(define (timeout-cmd secs) (-> (int) (seq sym))
  (let ((s (itos (min-int secs (/ (HANG-MS) 1000)))))
    (cond
      ((host-has? "timeout") (list "timeout" "-s" "KILL" s))
      ((host-has? "gtimeout") (list "gtimeout" "-s" "KILL" s))
      (else
        (list "python3" "-c"
          (cat
            (list "import subprocess,sys\ntry: sys.exit(subprocess.call(sys.argv[1:], timeout=" s
              "))\nexcept subprocess.TimeoutExpired: sys.exit(124)")))))))
(define (sh-timeout secs cmd) (-> (int sym) sym)
  (let ((s (itos (min-int secs (/ (HANG-MS) 1000)))))
    (cat
      (list "if command -v timeout >/dev/null 2>&1; then timeout " s " " cmd
        "; elif command -v gtimeout >/dev/null 2>&1; then gtimeout " s " " cmd
        "; else python3 -c \"import subprocess,sys\ntry: sys.exit(subprocess.call(sys.argv[1:], timeout=" s
        "))\nexcept subprocess.TimeoutExpired: sys.exit(124)\" " cmd "; fi"))))
(define (spawn js ms) (-> ((seq (seq (or sym int))) int) (seq Ran))
  (let* ((limit (min-int ms (HANG-MS))) (secs (/ (+ limit 999) 1000)))
    (ran-each (map (fn (j) (inner-job j secs)) js) limit)))
(define (inner-job j secs) (-> ((seq (or sym int)) int) (seq (or sym int)))
  (cond
    ((%null? j) j)
    ((lead? (%car j)) (%cons (%car j) (inner-job (%cdr j) secs)))
    (ON-MAC
      (app (list "sh" "-c" (cat (list "ulimit -t " secs " 2>/dev/null || :; exec env QX_INNER=1 \"$@\"")) "qx-job") j))
    (else
      (app
        (list (quote prlimit) (%symcat (quote --cpu=) (%symcat (itos secs) (quote :))) (cat (list "--rss=" (HEAP-ROOM)))
          (quote env) (quote QX_INNER=1))
        j))))
(define (lead? x) (let ((s (text-or-empty x))) (if (< 0 (%byte-len s)) (= (%symbyte s (- (%byte-len s) 1)) 47) #f)))
(define (names-of ps) (fold (fn (p t) (nm-put t (%car p) (%cdr p))) (quote ()) ps))
(define (job-deadline-law) (-> () Law)
  (let ((r (first-ran (run-within (list (list "sleep" "0.25")) 20))))
    (Law (quote check-wall-deadline)
      (cond
        ((not (= (job-limit 3600000) 60000)) "job ceiling is not one minute")
        ((not (= (job-limit 20) 20)) "short deadline changed")
        ((and (= (status-of r) -1) (not (< (ms-of r) 20))) #t)
        (else "sleep escaped the requested wall deadline")))))
(define (job-tree-law) (-> () Law)
  (let* ((r
           (first-ran
             (run-within (quote ((sh "-c" "sh -c 'sleep 50 & echo $! >&2; echo $$ >&2; wait' & echo $! >&2; wait")))
               500)))
         (left
           (ran-one
             (list "sh" "-c" "for p in $(echo \"$1\" | head -n 3); do ps -o stat= -p $p; done | grep -v Z" "left"
               (err-of r))
             5000)))
    (Law (quote check-stopped-job-leaves-nothing)
      (cond
        ((not (= (status-of r) -1)) "the job was not stopped")
        ((< (%byte-len (err-of r)) 6) "the job started nothing")
        ((%eq? (out-of left) "") #t)
        (else "programs of a stopped job still run")))))
(define (spawn-start js) (-> ((seq (seq (or sym int)))) (pair (pair int int) (seq Going)))
  (let* ((limit (HANG-MS)) (secs (/ (+ limit 999) 1000))) (start-jobs (map (fn (j) (inner-job j secs)) js) limit)))
