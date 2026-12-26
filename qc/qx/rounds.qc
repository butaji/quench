(define (around-mixed name with inner) (-> (str data data) data) (list (mixed-recipe name with (quote ())) inner))
(define (told-unit lower) (-> (data) data)
  (around-mixed "told-unit"
    (list (quote fn) (quote (lower))
      (quote (fn (program st at code ranks)
               (let
                 ((from (%sys-write (%symcat (quote from.) (%sys-show at)) (%sys-read (quote from))))
                  (placed
                    (%sys-write (%symcat (quote code.) (%sys-show at))
                      (%sys-show (%word (%add (%state) (%shl S-CODE 3))))))
                  (told
                    (%sys-write
                      (%symcat (%symcat (quote unit.) (%sys-show (%hash (%sys-show program))))
                        (%symcat (quote .) (%sys-show at)))
                      (%sys-show (lower program st at code (quote (0)))))))
                 (lower program st at code ranks)))))
    (mixed-printer lower)))
(define (told-spec spec) (-> (data) data) (around-mixed "told-spec" (TELLING) spec))
(define (TELLING) (-> () data)
  (list (quote let)
    (list
      (quote (fact
               (fn (fs x)
                 (if (%null? fs) fs (if (%eq? (%car (%car fs)) x) (%car (%cdr (%car fs))) (fact (%cdr fs) x))))))
      (quote (text-of
               (fn (ts got)
                 (if (%eq? (%kind ts) (quote list))
                   (text-of (%cdr ts) (if (%eq? (%kind (%car ts)) (quote sym)) (%car ts) got)) got)))))
    (quote (fn (spec-of)
             (fn (places nth pins)
               (let ((spec (spec-of places nth pins)))
                 (fn (table facts level)
                   (let ((loop (%eq? (fact facts (quote kind)) (quote loop))))
                     (let ((code (spec table facts level)))
                       (let
                         ((out
                            (%sys-write (quote from)
                              (%sys-show
                                (%cons (fact facts (quote name))
                                  (%cons (if loop (text-of (fact facts (quote body)) (quote ())) (quote ()))
                                    (%cons code (quote ()))))))))
                         code))))))))))
(define (telling-quench lang) (-> (sym) str)
  (let* ((main (main-image (%sys-text lang)))
         (units (unit-image lang "-told-units" told-spec told-unit))
         (out (%symcat units ".quench")))
    (if (< 0 (changed-at out))
      out
      (let* ((own (cat (list out "." (STAMP)))) (r (pack! own (STARTER) (list (list (exts-of lang) main units)))))
        (if (%eq? r 0) (begin (rename-file own out) out) (fail (%sys-text r)))))))
(define (exts-of lang) (text-in (map (fn (l) (spaced (%cdr l))) (keep (fn (l) (%eq? (%car l) lang)) (LANGS))) 0))
(define (fold-min xs)
  (let loop ((xs (%cdr xs)) (m (%car xs))) (if (%null? xs) m (loop (%cdr xs) (if (< (%car xs) m) (%car xs) m)))))
(define (fold-max xs)
  (let loop ((xs (%cdr xs)) (m (%car xs))) (if (%null? xs) m (loop (%cdr xs) (if (< m (%car xs)) (%car xs) m)))))
(define (le-word s at) (let loop ((i 7) (acc 0)) (if (< i 0) acc (loop (- i 1) (+ (* 256 acc) (%symbyte s (+ at i)))))))
(define (code-base s) (le-word s 40))
(define (page-end n) (-> (int) int) (* PAGE-SIZE (/ (+ n (- PAGE-SIZE 1)) PAGE-SIZE)))
(data Told
  (Told (at int told-at) (code int told-code) (key str told-key) (program data told-program) (from data told-from)))
(define (units-told dir) (-> (str) (seq Told))
  (last-told
    (msort (fn (a b) (< (told-at a) (told-at b)))
      (map (fn (f) (told-in dir f)) (keep (fn (f) (starts? "unit." f)) (texts-in (folder-names dir)))))))
(define (told-in dir f) (-> (str str) Told)
  (let ((dot (%find f "." 5)))
    (Told (int-in (one-in (%slice f (+ dot 1) (%byte-len f))))
      (int-in (one-in (read-text (cat (list dir "/code." (%slice f (+ dot 1) (%byte-len f))))))) (%slice f 5 dot)
      (shown-in (cat (list dir "/" f)))
      (kid (shown-in (cat (list dir "/from." (%slice f (+ dot 1) (%byte-len f))))) 1))))
(define (shown-in path) (-> (str) data) (one-in (cat (list "(quote " (read-text path) ")"))))
(define (last-told us) (-> ((seq Told)) (seq Told))
  (if (%null? us)
    us
    (if (any? (fn (u) (%eq? (told-key u) (told-key (%car us)))) (%cdr us))
      (last-told (%cdr us))
      (%cons (%car us) (last-told (%cdr us))))))
(define (told-image unit world) (-> (data data) str) (image-in "round" (list (quote lowered) unit) world))
(define (told-images links us) (-> (data (seq Told)) (seq str))
  (if (%null? us)
    (quote ())
    (match (%car us)
      ((Told at code _ unit _)
       (let ((img (told-image unit (list () code at (kid links 3) (kid links 4)))))
         (%cons img (told-images links (%cdr us))))))))
(define (unit-said u source) (-> (Told str) str)
  (match u
    ((Told _ _ _ unit from)
     (let ((ls (lines-in unit (quote ()))) (name (text-or-empty (kid from 0))) (loop (text-or-empty (kid from 1))))
       (cat
         (cond
           ((pair? ls) (list "compiled code of lines " (itos (fold-min ls)) " to " (itos (fold-max ls))))
           ((not (%eq? loop "")) (list "loop" (placed-said source loop)))
           ((not (%eq? name ""))
            (list "function " name
              (first-place source
                (list (cat (list "function " name "(")) (cat (list name " = ")) (cat (list name "("))))))
           (else (list "a method or a function without a name"))))))))
(define (LOST)
  (quote (("again" "asked before on the same path")
          ("call" "lost at a call")
          ("store" "lost at a write")
          ("join" "lost where two branches meet")
          ("given" "known to every caller")
          ("edge" "known before the loop, asked in each round"))))
(define (lost-said from) (-> (data) str)
  (let* ((r (asked-in (kid from 2))) (lost (kids-from r 1)))
    (cat
      (%cons
        (cat
          (list "  tests in its code: " (itos (int-in (kid r 0))) ", with an answer that was known: " (itos (len lost))
            (nl)))
        (map
          (fn (c)
            (let ((these (keep (fn (l) (%eq? (kid l 0) (kid c 0))) lost)))
              (if (%null? these)
                ""
                (cat
                  (list "    " (itos (len these)) " " (text-in c 1) ", such as " (text-in (%car these) 2) " in "
                    (text-in (%car these) 1) (nl))))))
          (LOST))))))
(define (placed-said source part) (-> (str str) str)
  (let ((at (%find source part 0)))
    (if (< at 0)
      ""
      (if (< (%find source part (+ at 1)) 0)
        (let ((a (source-line source at)) (b (source-line source (+ at (%byte-len part)))))
          (cat (if (= a b) (list " in line " (itos a)) (list " in lines " (itos a) " to " (itos b)))))
        ""))))
(define (first-place source parts) (-> (str (seq str)) str)
  (if (%null? parts)
    ""
    (let ((said (placed-said source (%car parts)))) (if (%eq? said "") (first-place source (%cdr parts)) said))))
(define (source-line s end) (-> (str int) int)
  (let loop ((i 0) (n 1)) (let ((e (%find s (nl) i))) (if (if (< e 0) #t (not (< e end))) n (loop (+ e 1) (+ n 1))))))
(define (lines-in t got) (-> (data (seq int)) (seq int))
  (cond
    ((not (pair? t)) got)
    ((if (sym? (%car t)) (int? (%cdr t)) #f) (%cons (int-in (%cdr t)) got))
    (else (lines-in (%cdr t) (lines-in (%car t) got)))))
(define (SETTLED) (-> () sym)
  "mkdir -p $0.d; cd $0.d; valgrind --tool=callgrind --instr-atstart=no --collect-jumps=yes --dump-instr=yes \
   --dump-line=no --callgrind-out-file=$0.%p $@ & p=$!; ran() { if [ -r /proc/$p/stat ]; then set -- $(cat \
   /proc/$p/stat); echo $((${14:-0})); else ps -o cputime= -p $p 2>/dev/null | awk -F: '{ if (NF == 3) print \
   int(($1*3600 + $2*60 + $3)*100); else if (NF == 2) print int(($1*60 + $2)*100); else print 0 }'; fi; }; from=0; \
   was=0; while kill -0 $p && [ $(ran) -lt 5000 ] && [ $(($(ran)-from)) -lt $((from > 200 ? from : 200)) ]; do sleep \
   0.1; now=$(ls | wc -l); if [ $now = 0 ] || [ $now != $was ]; then from=$(ran); fi; was=$now; done; \
   callgrind_control -i on $p; from=$(ran); while kill -0 $p && [ $(($(ran)-from)) -lt 100 ]; do sleep 0.1; done; kill \
   $p; wait $p; mv $0.$p $0; rm -f $0.[0-9]*; exit 0")
(define (counted cg) (-> (str) int)
  (let* ((t (%sys-read cg)) (s (if (%null? t) "" (%sys-text t))) (j (%find s "summary: " 0)))
    (if (< j 0) 0 (dec s (+ j 9) 0))))
(define (profiled! cg argv) (-> (str (seq sym)) int)
  (if (if (host-has? "valgrind") (host-has? "callgrind_control") #f)
    (begin
      (ran-one (app (list "sh" "-c" (SETTLED) cg) argv) (HANG-MS))
      (if (< 0 (counted cg))
        0
        (let* ((_ (unplace (list cg))) (r (first-ran (callgrind-from 60 from-start (list cg) (list argv) (quote ())))))
          (if (ran? (status-of r))
            0
            (let ((e (err-of r)))
              (fail
                (if (cut-off? e)
                  "the program ran longer than 60 seconds under the profiler: give it less work"
                  (%sys-text (last-line e)))))))))
    (fail "host profiler required: valgrind and callgrind_control")))
(define (paced-run lang)
  (let* ((parts (list (main-image (%sys-text lang)) (unit-image lang "-told-units" told-spec told-unit)))
         (out
           (memo (IMAGES) (cat (list (%sys-text lang) "-paced." (itos (hashes parts 7)) ".img"))
             (fn (tmp path) (wrote? tmp (cat (map read-text parts)))))))
    (list (STARTER) out (warmed-image lang))))
(define (rounds-prof ws)
  (let ((ts (texts-in ws)))
    (if (%eq? (word-first ts) "--paced")
      (rounds-of (paced-run (lang-of (text-in ts 1))) (drop ts 1))
      (rounds-of (list (telling-quench (lang-of (text-in ts 0)))) ts))))
(define (rounds-of exe ws) (-> ((seq str) (seq str)) data)
  (let* ((f (text-in ws 0))
         (lang (lang-of f))
         (main (main-image (%sys-text lang)))
         (units (unit-image lang "-told-units" told-spec told-unit))
         (cg (cat (list "/tmp/qx-prof." (STAMP) ".0.cg")))
         (done (profiled! cg (app exe (%cons (whole-path f) (drop ws 1)))))
         (told (units-told (%symcat cg ".d")))
         (_ (unplace (list cg)))
         (run (%cons main (told-images (image-links main) told)))
         (all (%symcat (text-in run (- (len-from run 0) 1)) ".all")))
    (begin
      (%sys-write (cat (list all ".map"))
        (cat (map (fn (i) (read-text (cat (list i ".map")))) (%cons main (%cons units (drop run 1))))))
      (files-apply "prof-report" (PROF-PROGRAM)
        (list "rounds" f all cg run (map (fn (u) (unit-said u (read-text f))) told) (%sys-text lang)
          (code-base (read-text units))))
      (each (fn (u) (say (list (unit-said u (read-text f)) (nl) (lost-said (told-from u))))) told)
      0)))
