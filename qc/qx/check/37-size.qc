; ---- residual size: what mix leaves of each Lua corpus file, against the file's own AST ----
; Per file: the AST is the quoted chunk that `qx job free lua` passes to lua-run; the residual is
; `qx job residual lua` (P1 of the chunk, with the library and the compiler residualized). Leaves are
; atoms (see `leaves`). A file's ratio is residual leaves / AST leaves; the total residual leaves is a
; shrink-only limit (lua-residual-leaves in LIMITS): a rise fails the law, a fall is recorded.
(define (RES-DIR) (quote qc/kernel/lua-tests/))
(define (RES-ROW) (quote lua-residual-leaves))
; The three fastest of the corpus (a residual job takes ~13 s, all ten run past the check's 60 s with the other laws).
(define (RES-FILES) (map (fn (f) (%symcat (RES-DIR) f)) (list "10-nested.lua" "01-arith.lua" "06-loops.lua")))
; A file's two jobs: its free term, then its P1 residual.
(define (RES-JOBS f) (list (job (quote free) (quote lua) f (quote ())) (job (quote residual) (quote lua) f (quote ()))))
(define (failed? o) (if (prefix? (bytes (quote error:)) (bytes o)) #t (prefix? (bytes (quote timeout-after-ms-)) (bytes o))))
; The call (lua-run (quote CHUNK) argv) of a free term, or #f. The library binds lua-run to a function
; too, so a call's first argument must be quoted.
(define (quoted-call? x) (if (%eq? (%kind x) (quote list)) (if (%null? x) #f (%eq? (%car x) (quote quote))) #f))
(define (find-lua-run v)
  (if (%eq? (%kind v) (quote list))
      (if (%null? v) #f
          (if (if (%eq? (%car v) (quote lua-run)) (if (%null? (%cdr v)) #f (quoted-call? (nth v 1))) #f) v (first-of find-lua-run v)))
      #f))
; A row is (name ast-leaves residual-leaves), or (name failure) when a job failed or no chunk is found.
(define (residual-row name free res)
  (let ((call (if (failed? free) #f (find-lua-run (%car (%sys-parse free))))))
    (cond ((failed? free) (list name (shorten free)))
          ((failed? res) (list name (shorten res)))
          ((if call #f #t) (list name (quote no-lua-run)))
          (else (list name (leaves (nth (nth call 1) 1)) (leaves (%car (%sys-parse res))))))))
(define (ok-row? r) (= (len r) 3))
; The ratio in hundredths (an integer): 1234 is 12.34.
(define (ratio100 r) (if (= (nth r 1) 0) 0 (/ (* 100 (nth r 2)) (nth r 1))))
(define (ratio-text r100)
  (let ((frac (- r100 (* 100 (/ r100 100)))))
    (cat (list (itos (/ r100 100)) (text (quote (46))) (if (< frac 10) (text (quote (48))) (text (quote ()))) (itos frac)))))
(define (worst-row rows) (if (%null? rows) (list (quote none) 0 0) (fold-max rows (%car rows))))
(define (fold-max rows best)
  (if (%null? rows) best (fold-max (%cdr rows) (if (< (ratio100 best) (ratio100 (%car rows))) (%car rows) best))))
(define (base-name f) (text (drop-n (bytes f) (len (bytes (RES-DIR))))))
(define (say-row r)
  (say (list (quote lua-residual) (sp) (nth r 0) (sp) (itos (nth r 2)) (sp) (quote /) (sp) (itos (nth r 1)) (sp) (quote leaves) (sp) (ratio-text (ratio100 r)) (quote x))))
; The limits file: each (name value) given replaces that row; the file's other rows keep theirs.
(define (set-limits! new)
  (let ((was (%car (%sys-parse (%sys-read (LIMITS))))))
    (%sys-write (LIMITS)
                (%sys-show (append (map (fn (w) (let ((n (keep (fn (x) (%eq? (%car x) (%car w))) new))) (if (%null? n) w (%car n)))) was)
                                   (keep (fn (x) (if (has? (fn (w) (%eq? (%car w) (%car x))) was) #f #t)) new))))
    0))
(define (limit-of name)
  (let ((h (keep (fn (w) (%eq? (%car w) name)) (%car (%sys-parse (%sys-read (LIMITS)))))))
    (if (%null? h) #f (nth (%car h) 1))))
; The total against its limit: #t when it holds (a fall is recorded), else the failure text.
(define (residual-verdict total)
  (let ((lim (limit-of (RES-ROW))))
    (if (if lim (< lim total) #f) (cat (list (itos total) (quote " > ") (itos lim)))
        (begin (if (if lim (< total lim) #t) (set-limits! (list (list (RES-ROW) total))) 0) #t))))
(define (failures-text bad) (cat (map (fn (r) (cat (list (nth r 0) (sp) (nth r 1) (quote "; ")))) bad)))
; The law: one run of the free and residual jobs of every Lua corpus file, through run-jobs at once.
(define (lua-residual-laws)
  (let ((start (%sys-clock)) (files (RES-FILES)))
    (let ((outs (run-jobs (append-all (map RES-JOBS files)))))
      (let ((rows (map (fn (i) (residual-row (base-name (nth files i)) (nth outs (* 2 i)) (nth outs (+ 1 (* 2 i))))) (range 0 (len files)))))
        (let ((bad (keep (fn (r) (if (ok-row? r) #f #t)) rows)) (ok (keep ok-row? rows)))
          (each say-row ok)
          (let ((total (sum (map (fn (r) (nth r 2)) ok))))
            (say (list (quote lua-residual) (sp) (quote total) (sp) (itos total) (sp) (quote leaves) (sp) (quote worst) (sp) (ratio-text (ratio100 (worst-row ok))) (quote x)
                       (sp) (quote in) (sp) (itos (- (%sys-clock) start)) (sp) (quote ms)))
            (list (list (quote lua-residual-size) (if (%null? bad) (residual-verdict total) (failures-text bad))))))))))
