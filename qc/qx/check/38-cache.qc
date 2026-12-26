(data CacheEdit (CacheEdit (name sym edit-name) (file sym) (cmd sym)))
(define (CACHE-EDITS) (-> () (seq CacheEdit))
  (list
    (CacheEdit (quote lua) (quote qc/kernel/lua-stmt.qc)
      "printf '\\n(define (qx-cache-probe x) x)\\n' >> qc/kernel/lua-stmt.qc")
    (CacheEdit (quote heap) (quote qc/kernel/shape.qc)
      (cat
        (list "I=$(" (qx) " show image x.lua) && "
          (sh-sed-file "s/(if (%lt (%load s 2) 0) s/(if (%le (%add 1 (%load s 2)) 0) s/" "qc/kernel/shape.qc")
          " && N=$(" (qx)
          " show image x.lua) && { ! cmp -s $I $N || { echo the object layout changed and the image did not; false; }; \
           }")))
    (CacheEdit (quote space) (quote qc/kernel/lua-chunk.qc)
      (cat
        (list "I=$(" (qx) " show image x.lua) && " (sh-sed-file "1s/$/ /" "qc/kernel/lua-chunk.qc") " && N=$(" (qx)
          " show image x.lua) && { [ $I = $N ] || { echo a space made a new image: the checker and mix ran again; \
           false; }; }")))
    (CacheEdit (quote qs) (quote qc/kernel/print.qc)
      "printf '\\n(define (qx-cache-probe x) x)\\n' >> qc/kernel/print.qc")
    (CacheEdit (quote expander) (quote qc/kernel/surface.qc)
      (sh-sed-file "1s/^(let ((/(let ((qx-cache-probe 0) (/" "qc/kernel/surface.qc"))))
(define (cache-job e) (-> (CacheEdit) (seq (or sym int)))
  (match e
    ((CacheEdit _ _ cmd)
     (list (quote sh) (quote -c)
       (cat
         (list
           (quote "R=$(pwd); T=$(mktemp -d) || exit 1; trap 'rm -rf $T' EXIT; cp -r qc $T/ && ln -s $R/tests $T/tests \
                   && mkdir -p $T/target && ln -s $R/target/qx-image $T/target/qx-image && mkdir -p $R/target/qx-keep \
                   $R/target/qx-printed && ln -s $R/target/qx-printed $T/target/qx-printed && ln -s $R/target/qx-keep \
                   $T/target/qx-keep && ln -s $R/target/qx-expand $T/target/qx-expand && ln -s $R/target/qx-slow \
                   $T/target/qx-slow && mkdir $T/target/qx-typed && { set -- \"$R\"/target/qx-typed/*.kept; [ ! -f \
                   \"$1\" ] || ln \"$@\" \"$T/target/qx-typed/\" 2>/dev/null || cp \"$@\" \"$T/target/qx-typed/\" || \
                   exit 1; } && cd $T && ")
           cmd (quote " && printf 'print(\"hi\", 1+2)\\n' > p.lua && ") (qx) (quote " run p.lua")))))))
(define (p1-distinct) (-> () Law)
  (let* ((file (cat (list (tree-tmp "cache-p1-") (process-number) ".lua")))
         (run
           (fn (k)
             (begin
               (projection-write file (cat (list "local s=0 for i=1," k " do s=s+i end print(s)\n")))
               (outcome (run-one (list (qx) "show" "p1-value" file))))))
         (a (run "1000"))
         (b (run "10"))
         (_ (remove-file file)))
    (Law (quote cache-p1-per-program)
      (if (and (%eq? a "500500\n") (%eq? b "55\n"))
        #t
        (cat (list "P1 sums after changing the loop bound: " (shorten a) " and " (shorten b)))))))
(define (swapped-job)
  (list (quote sh) (quote -c)
    (cat
      (list
        "T=$(mktemp -d); for d in 'a - b' 'b - a'; do echo \"local a, b = os.time(), os.clock() print($d)\" > \
         $T/p.lua; "
        (qx) " show p1-image $T/p.lua; echo; done | grep img | sort -u | wc -l; rm -rf $T"))))
(define (p1-ordered)
  (let ((r (ran-nth (run-all (list (swapped-job))) 0)))
    (Law (quote cache-key-keeps-order)
      (if (has-text? "2" (text-or-empty (out-of r)))
        #t
        (cat (list "programs that compute a - b and b - a share a P1 image: " (shorten (%sys-show (out-of r)))))))))
(define (cache-versions) (-> () (seq Law))
  (let* ((cmd
           "set -e; for x in 10 11 10; do echo \"(%add $x 21)\" > \"$1\"; touch -r \"$2\" \"$1\"; \"$3\" show value \
            \"$1\"; done")
         (said (outcome (run-one (list "sh" "-c" cmd "versions" (tmp "cache-edit") (written "cache-time" "0") (qx))))))
    (list (Law (quote cache-restored-mtime) (if (%eq? said "313231") #t (shorten (%sys-show said)))))))
(define (cache-laws)
  (let* ((versions (cache-versions))
         (pending (spawn-start (answer-jobs)))
         (keys (list (p1-ordered) (p1-distinct) (keep-follows-tool)))
         (answers (answer-laws (await-jobs pending))))
    (concat (list versions keys answers (cache-laws-edits)))))
(define (answer-jobs) (-> () (seq (seq sym)))
  (list (list (qx) "show" "kept-remade" "answers") (list (qx) "show" "kept-types" "mix")))
(define (answer-check name r expected msg) (-> (sym Ran sym sym) Law)
  (Law name
    (if (and (ran? r) (%eq? (out-of r) (%symcat expected (nl))))
      #t
      (%symcat msg (shorten (text-or-empty (outcome r)))))))
(define (answer-laws rs) (-> ((seq Ran)) (seq Law))
  (list (answer-check (quote kept-remade) (ran-nth rs 0) "the same all" "kept answers compared with fresh answers: ")
    (answer-check (quote kept-types) (ran-nth rs 1) "3 edits, the same as with nothing kept" "types after edits: ")))
(define (driver-key root) (-> (str) int) (driver-key-from root (manifest-rows (cat (list root "/qc/files.qc")))))
(define (keep-follows-tool)
  (let* ((t (tmp "keep-tool"))
         (q (cat (list t "/qc")))
         (_ (make-dir q))
         (_ (%sys-write (cat (list q "/files.qc")) "((driver qc/a.qc))"))
         (_ (%sys-write (cat (list q "/a.qc")) "(define (f x) x)\n"))
         (a (driver-key t))
         (again (driver-key t))
         (_ (%sys-write (cat (list q "/a.qc")) "(define (f x) x)\n(define (g x) x)\n"))
         (b (driver-key t)))
    (Law (quote kept-results-follow-the-tool)
      (cond
        ((not (= a again)) "the key of the same tool text changed between two reads")
        ((= a b) "one more line in a driver file left every kept result's key the same, so old results would be read")
        (else #t)))))
(define (cache-laws-edits) (let ((es (CACHE-EDITS))) (cache-verdicts es (run-all (map cache-job es)))))
(define (verdicts-by judge ws rs)
  (if (%null? ws) (quote ()) (%cons (judge (%car ws) (ran-nth rs 0)) (verdicts-by judge (%cdr ws) (drop rs 1)))))
(define (cache-verdicts es rs) (verdicts-by cache-verdict es rs))
(define (cache-verdict e r) (-> (CacheEdit Ran) Law)
  (Law (%symcat (quote cache-warm-after-) (edit-name e))
    (if (if (ran? r) (%eq? (out-of r) (quote "hi	3\n")) #f)
      #t
      (cat (list (quote "got ") (shorten (%sys-show (out-of r))) (quote " ") (shorten (%sys-show (err-of r))))))))
