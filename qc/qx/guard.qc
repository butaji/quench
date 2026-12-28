(define (types-path w r)
  (in-root
    (cat
      (list "target/qx-typed/"
        (itos
          (mixed (mixed (recipe-key r) (%hash w))
            (mixed (recipe-key (checker-tool))
              (hashes
                (%cons (in-root "qc/shapes.qc")
                  (app (sources-in r) (if (program-of w) (quote ()) (border-files (source-kind w)))))
                (%hash (LOWERER))))))))))
(define (types-job w r path term)
  (alone-job path w r term
    (fn (ls) (memo-done! path (fn (tmp) (keep-text! tmp (cat (map (fn (l) (cat (list l (nl)))) ls))))))))
(define (typed-path w)
  (let* ((r (typed-recipe w)) (path (types-path w r)))
    (if (< 0 (changed-at path)) path (begin (jobs-run! (list (types-job w r path (realize r)))) (types-path w r)))))
(define (typed-list w) (read-text (typed-path w)))
(define (typed-table-path path) (cat (list path ".typed")))
(define (parts-of w)
  (if (program-of w)
    (if (%eq? w "mix") (list w "specializer") (list w))
    (let ((l (source-kind w))) (if (%eq? l (quote qc)) (list w) (list w (parser-group l))))))
(define (uniq-jobs js) (-> ((seq Job)) (seq Job))
  (let ((seen (tbl-new 0)))
    (keep (fn (j) (let ((p (job-path j))) (if (%eq? p "") #t (if (tbl-has? seen p) #f (begin (tbl-put! seen p p) #t)))))
      js)))
(define (judge-places ws needed more)
  (let loop ((todo ws) (paths (quote ())) (jobs more))
    (if (%null? todo)
      (if (%null? jobs)
        (concat-map places-in (rev paths))
        (begin (jobs-run! (uniq-jobs jobs)) (concat-map untyped-in ws)))
      (let* ((w (%car todo))
             (r (typed-recipe w))
             (path (types-path w r))
             (known (< 0 (changed-at path)))
             (asked (if known jobs (%cons (types-job w r path (realize (text-recipe r))) jobs))))
        (loop (%cdr todo) (%cons path paths)
          (if (and known (not (mem? w needed))) asked (app (later-jobs r (quote ())) asked)))))))
(define (places-in path) (-> (str) (seq str)) (keep non-blank? (lines-of (read-text path))))
(define (untyped-parts w) (concat (map untyped-in (parts-of w))))
(define (untyped-in w) (places-in (typed-path w)))
(define (TOOL-PROGRAMS) (quote ("driver" "printer" "checker" "slow" "surface")))
(define (judged! w) (judged-all! (%cons w (TOOL-PROGRAMS)) (quote ())))
(define (judged-with! w more) (judged-all! (%cons w (TOOL-PROGRAMS)) more))
(define (said-names ws) (cat (map (fn (w) (cat (list " " w))) ws)))
(define (judged-all! ws more)
  (let ((ls (keep (fn (l) (not (name-flow-row? l))) (judge-places (concat-map parts-of ws) (parts-of (%car ws)) more))))
    (if (%null? ls)
      0
      (fail
        (cat
          (refused ls
            (cat
              (list "ill-typed QC refused (types and effects, not checks):" (said-names ws) " have "
                (itos (len-from ls 0))
                " places without a proven type, with a test whose answer the types already give (told), or with a \
                 write into a block that belongs to somebody else. Return a new block, or, only where a running \
                 program's own data changes, declare it before the function: (changes FUNCTION PARAMETER). qx show \
                 alone "
                (text-in ws 0) " lists them all, the first are:"))))))))
(define (runtime-of w)
  (concat-map
    (fn (l) (case (%car l) ((qc node) (quote ())) (else (list (cat (list "x." (%car l))) (parser-group (%car l))))))
    (langs-of w)))
(define (file-programs ws)
  (concat (map (fn (w) (if (ends? ".qc" w) (if (tree-file? w) (list w) (quote ())) (runtime-of w))) ws)))
(define (tree-file? w)
  (if (%null? (folder-names w)) (if (= (%symbyte w 0) 47) (= (%find w (cat (list (HOME-DIR) "/")) 0) 0) #t) #f))
(define (command-programs c ws)
  (case c
    ((check) (app (quote ("check" "mix" "prof")) (TOOL-PROGRAMS)))
    ((show)
     (if
       (has-text? (cat (list " " (text-in ws 0) " "))
         " zero read alone sources copies reach lowered unit-table table-of facts typed-facts analysis maker begun ")
       (quote ())
       (app (file-programs ws) (app (quote ("mix" "prof")) (TOOL-PROGRAMS)))))
    ((prof) (app (file-programs ws) (app (quote ("mix" "prof")) (TOOL-PROGRAMS))))
    (else (quote ()))))
(define (inner-programs c ws)
  (if (if (%eq? c "show") (%eq? (text-in ws 0) "value") #f)
    (keep (fn (w) (ends? ".qc" w)) (file-programs ws))
    (quote ())))
(define (refused ls head)
  (if (%null? ls)
    ls
    (%cons head
      (app (map (fn (l) (cat (list (nl) "  " (place (row-fn l) (quote ())) ": " l))) (take ls 20)) (list (nl))))))
(define (zero-names) (-> () (seq sym))
  (map (fn (r) (text-or-empty (kid r 0))) (keep (fn (r) (not (prog-flag? r (quote nozero)))) (program-rows))))
(define (ZERO-PROGRAMS)
  (app
    (map (fn (l) (cat (list "x." (%sys-text (%car l)))))
      (keep (fn (l) (if (%eq? (%car l) (quote qc)) #f (%eq? (parsed-as (%car l)) (%car l)))) (LANGS)))
    (app (zero-names) (parser-names))))
(define (read-whole fs) (-> ((seq str)) int)
  (begin (each (fn (f) (begin (say (list f)) (%sys-parse (read-text (in-root f))))) fs) 0))
(define (must-read-whole fs) (-> ((seq str)) int)
  (let ((r (ran-one (app (list "env" "QX_INNER=1" (EXE) "show" "read") fs) (HANG-MS))))
    (if (= (status-of r) 0)
      0
      (fail
        (cat
          (%cons "a file that can't be read: "
            (rev
              (concat
                (map (fn (l) (list " " l))
                  (take (rev (keep (fn (l) (< 0 (%byte-len l))) (lines-of (out-of r)))) 2))))))))))
(define (show-zero)
  (let* ((ix (begin (each no-comment! (in-roots (FILES (quote specializer)))) (def-index)))
         (here? (fn (f) (not (has-text? "-tests/" f))))
         (fs (keep here? (qc-files "qc")))
         (fns (keep (fn (n) (here? (tbl-get ix n ""))) (tbl-keys ix)))
         (lone (outside-files fs (per-file fns (fn (n) (tbl-get ix n ""))))))
    (let ((us (zero-part ix fs fns)))
      (begin
        (must-read-whole fs)
        (each (fn (p) (out (part-line p (keep (fn (f) (%eq? (part-of f) p)) fs) us))) (PARTS))
        (each (fn (f) (out (cat (list f ": in no checked program, and no checked program reads it" (nl))))) lone)
        (show-name-flows)
        (let ((n (+ (sum-of us fs 0) (int-in (tbl-get us "program" 0)))) (k (len-from lone 0)))
          (if (if (= n 0) (= k 0) #f)
            0
            (fail
              (cat
                (list (itos n) " untyped or impure places (" (itos (int-in (tbl-get us "program" 0)))
                  " at a program's top level), " (itos k)
                  " QC files in no checked program; qx show alone PROGRAM lists the places")))))))))
(define (show-name-flows) (say (list "name flows: " (itos (len (name-flow-rows))))))
(define (program-sources w) (-> (str) (seq str))
  (map from-root (if (%eq? w "prelude") (PRELUDE) (recipe-files (typed-recipe w)))))
(define (recipe-files r)
  (cond
    ((head-is? r (quote %qx-ex)) (texts-in (term-at r 1)))
    ((head-is? r (quote %qx-form)) (list (text-in r 1)))
    ((pair? r) (app (recipe-files (%car r)) (recipe-files (%cdr r))))
    (else (quote ()))))
(define (key-set-of xs) (tbl-filled xs (fn (t x) (tbl-put! t x x))))
(define (outside-files fs fn-counts) (-> ((seq str) CountTable) (seq str))
  (let* ((in (key-set-of (concat (map program-sources (ZERO-PROGRAMS)))))
         (code-dirs (key-set-of (map dir-of (tbl-keys in))))
         (law-fs (program-sources "check"))
         (law-set (key-set-of law-fs))
         (laws (key-set-of (concat-map file-refs law-fs)))
         (other (key-set-of (concat-map file-refs (keep (fn (f) (not (tbl-has? law-set f))) (tbl-keys in))))))
    (keep
      (fn (f) (if (tbl-has? in f) #f (not (ref-hit? f laws other (= 0 (int-in (tbl-get fn-counts f 0))) code-dirs))))
      fs)))
(define (qc-refs-in t i acc) (-> (str int (seq sym)) (seq sym))
  (let ((at (%find t "qc/" i)))
    (if (< at 0)
      acc
      (let ((end (path-end t (+ at 3))))
        (qc-refs-in t end (add-dir-prefixes (%slice t at end) 3 (%cons (%slice t at end) acc)))))))
(define (path-end t j) (-> (str int) int)
  (if (< j (%byte-len t))
    (let ((c (%symbyte t j))) (if (if (< c 33) #t (mem? c (quote (34 39 40 41)))) j (path-end t (+ j 1))))
    j))
(define (add-dir-prefixes s i acc) (-> (str int (seq sym)) (seq sym))
  (let ((at (%find s "/" i))) (if (< at 0) acc (add-dir-prefixes s (+ at 1) (%cons (%slice s 0 at) acc)))))
(define (file-refs f) (-> (str) (seq sym)) (qc-refs-in (file-text (in-root f)) 0 (quote ())))
(define (ref-hit? f laws other all? code-dirs)
  (all v w c)
  (-> (str (HashTable str v) (HashTable str w) truth (HashTable str c)) bool)
  (if (if (tbl-has? laws f) #t (if all? (tbl-has? other f) #f)) #t (folder-hit? (dir-of f) laws other all? code-dirs)))
(define (folder-hit? d laws other all? code-dirs)
  (all v w c)
  (-> (str (HashTable str v) (HashTable str w) truth (HashTable str c)) bool)
  (if (if (%eq? d "") #t (tbl-has? code-dirs d))
    #f
    (let ((s (%slice d 0 (- (%byte-len d) 1))))
      (if (if (tbl-has? laws s) #t (if all? (tbl-has? other s) #f))
        #t
        (folder-hit? (dir-of s) laws other all? code-dirs)))))
(define (PARTS) (quote ("JS" "Lua" "WASM" "parsers" "mix" "printer" "checker" "qx tools" "shared libraries")))
(define (part-line p fs us)
  (let ((done (len-from (keep (fn (f) (= 0 (int-in (tbl-get us f 0)))) fs) 0)))
    (cat
      (list p ": " (itos done) " of " (itos (len-from fs 0)) " files done, " (itos (sum-of us fs 0))
        " untyped or impure places" (nl)))))
(define (sum-of t fs n) (if (%null? fs) n (sum-of t (%cdr fs) (+ n (int-in (tbl-get t (%car fs) 0))))))
(define (part-of f)
  (cond
    ((starts? "qc/kernel/syntax/" f) "parsers")
    ((%eq? f "qc/shapes.qc") "checker")
    ((starts? "qc/qx/" f) "qx tools")
    ((starts? "qc/kernel/" f) (kernel-part (stem-of f 10 10)))
    (else "shared libraries")))
(define (stem-of f i j)
  (if (if (< j (%byte-len f)) (if (= (%symbyte f j) 45) #f (not (= (%symbyte f j) 46))) #f)
    (stem-of f i (+ j 1))
    (%slice f i j)))
(define (kernel-part s)
  (case s
    ((js) "JS")
    ((lua) "Lua")
    ((wasm wast) "WASM")
    ((qs layout ops) "printer")
    ((ty) "checker")
    ((bta agree agree-run agree-shape agree-flat agree-live agree-plain agree-learn agree-out agree-parts spec clean
       rules slots held alike unread kin branch frames grow descent words slow)
     "mix")
    (else "shared libraries")))
(data (FileSlots bare) (FileWords (words (block (rest (or nil (pair sym sym)))))))
(data (FileTable bare) (FilesIn (words (block int FileSlots))))
(data (CountSlots bare) (CountWords (words (block (rest (or nil (pair sym int)))))))
(data (CountTable bare) (CountsIn (words (block int CountSlots))))
(define (name-flow-row? l) (-> (str) truth) (starts? "((name-flow " l))
(define (name-flow-rows) (-> () (seq str))
  (tbl-keys (tbl-set-of (keep name-flow-row? (judge-places (ZERO-PROGRAMS) (quote ()) (quote ()))))))
(define (zero-part ix fs fns) (-> (FileTable (seq sym) (seq sym)) CountTable)
  (let* ((word " untyped")
         (rows
           (tbl-keys
             (tbl-set-of
               (keep (fn (l) (not (name-flow-row? l))) (judge-places (ZERO-PROGRAMS) (quote ()) (quote ()))))))
         (us (per-file rows (fn (r) (file-of ix (fn-key (row-fn r))))))
         (bad (tbl-set-of (map (fn (r) (fn-key (row-fn r))) rows))))
    (begin
      (each (fn (f) (out (cat (list f " " (itos (int-in (tbl-get us f 0))) word (nl))))) fs)
      (out
        (cat
          (list (itos (len-from (keep (fn (f) (= 0 (int-in (tbl-get us f 0)))) fs) 0)) " of " (itos (len-from fs 0))
            " QC files at 0" word (nl))))
      (out
        (cat
          (list (itos (len-from (keep (fn (n) (not (tbl-has? bad n))) fns) 0)) " of " (itos (len-from fns 0))
            " top-level QC names at 0" word (nl))))
      us)))
(define (non-blank? l) (< 0 (%byte-len l)))
(define (row-fn l) (let ((r (one-in l))) (if (%eq? (%kind r) (quote list)) (kid r 1) (quote program))))
(define (def-index) (tbl-of (index-defs (HOME-DIR) (qc-files "qc") (quote ()))))
(define (index-defs dir fs rows)
  (if (%null? fs)
    rows
    (index-defs dir (%cdr fs)
      (let ((x (%sys-read (cat (list dir "/" (%car fs))))))
        (if (%null? x) rows (index-lines (lines-of x) (%car fs) rows))))))
(define (index-lines ls f rows)
  (if (%null? ls)
    rows
    (index-lines (%cdr ls) f (let ((n (head-name (%car ls)))) (if n (%cons (%cons n f) rows) rows)))))
(define (head-name l)
  (cond
    ((starts? "(define (" l) (token-at l 9))
    ((starts? "(define " l) (token-at l 8))
    ((starts? "(" l) (token-at l 1))
    (else #f)))
(define (token-at l i) (let ((j (token-end l i))) (if (< i j) (%slice l i j) #f)))
(define (token-end l j) (if (< j (%byte-len l)) (case (%symbyte l j) ((32 40 41 9) j) (else (token-end l (+ j 1)))) j))
(define (file-of ix name) (tbl-get ix (%sys-text name) "program"))
(define (per-file rows key-of)
  (let ((t (tbl-new 0)))
    (begin (each (fn (r) (let ((k (key-of r))) (tbl-put! t k (+ 1 (int-in (tbl-get t k 0)))))) rows) t)))
(define (fn-key name)
  (let* ((t (%sys-text name)) (at (%find t "%" 1)))
    (if (< 0 at) (if (all-digits? t (+ at (if (%eq? (%symbyte t (+ at 1)) 110) 2 1))) (%slice t 0 at) t) t)))
(define (all-digits? t i)
  (if (< i (%byte-len t)) (if (< 47 (%symbyte t i)) (if (< (%symbyte t i) 58) (all-digits? t (+ i 1)) #f) #f) #t))
(define (breaches-in d) (map (fn (r) (list (text-in r 0) (text-in r 1) (text-in r 2) (text-in r 3))) d))
(define (checker-input! w)
  (let* ((r (typed-recipe w))
         (inp
           (typed-input w r (realize (text-recipe r)) (if (program-of w) (quote qc) (source-kind w)) #f (quote places)
             (list (quote ()))))
         (in (in-root (cat (list "target/qx-typed/checker-in." w)))))
    (if ((data-in inp) in) (say (list (checker-image) " " in)) (fail (cat (list "cannot write " in))))))
