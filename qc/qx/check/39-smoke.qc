(data ShowWord (ShowWord (kind sym) (file sym)))
(define (SHOW-WORDS) (-> () (seq ShowWord))
  (list (ShowWord (quote tree) (quote qc/qx/check/prof/sum.lua)) (ShowWord (quote qc) (quote qc/qx/check/prof/sum.lua))
    (ShowWord (quote free) (quote qc/qx/check/prof/sum.lua)) (ShowWord (quote why) (quote qc/qx/check/prof/sum.lua))
    (ShowWord (quote p1) (quote qc/qx/check/prof/sum.lua)) (ShowWord (quote value) (quote qc/qx/check/prof/sum.lua))
    (ShowWord (quote value) (quote qc/qx/check/prof/one.qc)) (ShowWord (quote image) (quote qc/qx/check/prof/sum.lua))
    (ShowWord (quote native) (quote qc/qx/check/prof/one.qc))
    (ShowWord (quote p1-image) (quote qc/qx/check/prof/loop.lua))
    (ShowWord (quote p1-image) (quote qc/qx/check/prof/loop.js))))
(define (show-job w) (match w ((ShowWord k f) (list (qx) (quote show) k f))))
(define (AOT-SMOKE) (-> () sym)
  " && target/release/qx build-dev aot && T=$(mktemp -d) && for l in lua js ts; do target/quench-aot aot tests/aot.$l \
   $T/$l && (cd $T && ./$l x.lua 'two words'); done; target/quench-aot aot tests/aot-global.js $T/global && $T/global; \
   target/quench-aot aot tests/aot-console.js $T/console && [ \"$($T/console 2>/dev/null)\" = \"$(target/quench-dev \
   tests/aot-console.js 2>/dev/null)\" ] && echo aot console ok; W=0; N=0; while IFS= read -r L; do printf %s \"$L\" > \
   $T/log.js; target/quench-aot aot $T/log.js $T/log && [ \"$($T/log 2>&1)\" = \"$(NODE_OPTIONS=--no-deprecation \
   target/quench-dev $T/log.js 2>&1)\" ] || W=1; [ $(wc -c < $T/log | tr -d ' ') -lt 20000000 ] && N=$((N+1)); done < \
   tests/aot-logs.txt; echo aot logs $W $N; target/quench-aot aot tests/aot-node.js $T/node && (cd $T && printf \
   'one\nquit\n' | ./node --version x; echo aot node exit $?); rm -r $T")
(define (SMOKE-PROGRAMS) (-> () (seq sym))
  (list "sh" "-c" (cat (list (qx) " build-dev && sh tests/smoke-programs.sh"))))
(define (SMOKE-JOBS) (-> () (seq (seq sym)))
  (app
    (list (list (qx) (quote prof) (quote qc/qx/check/prof/sum.lua))
      (list (qx) (quote prof) (quote p1) (quote qc/qx/check/prof/sum.lua))
      (list "sh" "-c" (cat (list (starter) " $(" (qx) " show image x.lua) qc/qx/check/prof/sum.lua")))
      (list (qx) (quote check) (quote test262) (quote built-ins/Array/prototype/map/length.js))
      (list "sh" "-c" (cat (list (starter) " $(" (qx) " show native qc/qx/check/prof/wide.qc)")))
      (list "sh" "-c" (cat (list (starter) " $(" (qx) " show image x.lua) tests/lua-hot-overflow-collect.lua")))
      (list (qx) (quote check) (quote vm) (quote f-mark-collect) (quote f-nested-try) (quote f-gc-at-end))
      (list (qx) (quote show) (quote kept-printed) (quote checker))
      (list "sh" "-c" (cat (list (starter) " $(" (qx) " show native qc/qx/check/prof/closure-beside-value.qc)")))
      (list "sh" "-c"
        (cat
          (list (qx) " build-dev && " (qx)
            " show p1-value tests/lua-gc-far.lua && target/quench-dev tests/lua-args.lua one 'two words' && for t in \
             method return; do for m in '' --no-jit; do target/quench-dev $m tests/lua-$t.lua || exit 1; done; done && \
             d=$(mktemp -d /tmp/qx.XXXXXX) && mkfifo $d/pipe $d/done && { (while :; do : > $d/pipe; read x < $d/done; \
             done) & w=$!; "
            (sh-timeout 60 "target/quench-dev tests/js-read-empty-pipe.js $d")
            "; r=$?; kill $w; rm -r $d; exit $r; }")))
      (list (qx) (quote show) (quote p1-value) "tests/lua-args.lua" "one" "two words")
      (list "sh" "-c"
        (cat
          (list "[ -e tests/wasi/tests ] || git submodule update -q --init --depth 1 tests/wasi; I=$(" (qx)
            " show image x.wasm | tail -1) && for m in '' --no-jit; do sh tests/wasi.sh \"" (starter)
            " $I $m\" || exit 1; done")))
      (list "sh" "-c"
        (cat
          (list "d=$(mktemp -d /tmp/qx.XXXXXX) && cp " (qx)
            " $d/qx && $d/qx show start && echo a first start ends well; r=$?; rm -r $d; exit $r"))))
    (map show-job (SHOW-WORDS))))
(define (smoke-program-laws r) (-> (Ran) (seq Law))
  (list (smoke (quote hot-function-compiled) r (quote "hot function ok") (quote out))
    (smoke (quote smoke-programs-end-well) r (quote "smoke programs end well") (quote out))
    (smoke (quote hot-loop-compiled) r (quote "hot loop ok") (quote out))
    (smoke (quote ts-types-keep-answers) r (quote "types keep every answer") (quote out))
    (smoke (quote ts-module-stays-live) r (quote "ts module ok") (quote out))
    (smoke (quote ts-hot-types-compiled) r (quote "ts hot types ok") (quote out))
    (smoke (quote js-hot-function-compiled) r (quote "js hot function ok") (quote out))
    (smoke (quote js-hot-loop-compiled) r (quote "js loops hand over ok") (quote out))
    (smoke (quote js-hot-method-compiled) r (quote "js hot method ok") (quote out))
    (smoke (quote js-for-of-frames) r
      (quote "1,2,3\nReferenceError Cannot access 'y' before initialization\n4\n2\nclosed\nclosed\nx1\n35 \
              33\na1\nb2\n1\nundefined\n3\n7\n1 2 2\nx y\na.ñ.\np")
      (quote out))
    (smoke (quote js-layouts) r
      (quote "90000 3 3 11 42 15 3 9 NaN false 3 4 got 6 106 NaN NaN NaN true true 3 x 1 3 39 5 a,b 17 1 a\n90000 3 3 \
              11 42 15 3 9 NaN false 3 4 got 6 106 NaN NaN NaN true true 3 x 1 3 39 5 a,b 17 1 a")
      (quote out))
    (smoke (quote js-iterate) r (quote "js iterate ok\njs iterate ok") (quote out))
    (smoke (quote js-shaped-json) r (quote "js shaped json ok\njs shaped json ok") (quote out))
    (smoke (quote js-loop-kinds) r (quote "js hot loop ok") (quote out))
    (smoke (quote ts-hot-function-compiled) r (quote "ts hot function ok") (quote out))
    (smoke (quote js-large-texts) r (quote "js large texts ok") (quote out))
    (smoke (quote js-array-holes) r (quote "js array holes ok") (quote out))
    (smoke (quote js-global-read) r (quote "js global reads ok") (quote out))
    (smoke (quote js-proto-chain) r (quote "js proto chain ok") (quote out))
    (smoke (quote js-instanceof-classes) r (quote "js instanceof classes ok") (quote out))
    (smoke (quote js-hot-class) r (quote "js hot class ok") (quote out))
    (smoke (quote js-prototype-changes) r (quote "js prototypes ok\njs prototypes ok") (quote out))
    (smoke (quote js-arguments) r (quote "js arguments ok\njs arguments ok") (quote out))
    (smoke (quote js-http2) r (quote "js http2 ok\njs http2 ok") (quote out))
    (smoke (quote js-worker) r (quote "js worker ok\njs pipe ok") (quote out))
    (smoke (quote js-regexp-ways) r (quote "js regexp ways ok\njs regexp ways ok") (quote out))
    (smoke (quote js-proto-kin) r (quote "js proto kin ok\njs proto kin ok") (quote out))
    (smoke (quote js-int-bits) r (quote "js int bits ok\njs int bits ok") (quote out))
    (smoke (quote js-int-product) r (quote "js int product ok\njs int product ok") (quote out))
    (smoke (quote js-int32-edges) r (quote "js int32 edges ok\njs int32 edges ok") (quote out))
    (smoke (quote js-instanceof) r (quote "js instanceof ok\njs instanceof ok") (quote out))
    (smoke (quote js-fixed-calls) r (quote "js fixed calls ok") (quote out))
    (smoke (quote no-jit-makes-no-code) r (quote "no-jit ok") (quote out))
    (smoke (quote modes-agree) r (quote "both modes answer alike") (quote out))
    (smoke (quote lua-stdin) r (quote "lua stdin ok\nlua stdin ok") (quote out))
    (smoke (quote lua-finalizers) r (quote "lua finalizers ok\nlua finalizers ok\nlua finalizers ok\nlua finalizers ok")
      (quote out))))
(define (smoke-laws rs)
  (app
    (list (smoke (quote prof-runs) (ran-nth rs 0) (quote " instructions; lua5.4 ") (quote err))
      (smoke (quote prof-p1-runs) (ran-nth rs 1) (quote " instructions; lua5.4 ") (quote err))
      (smoke (quote run-runs) (ran-nth rs 2) (quote "500500") (quote out))
      (smoke (quote test262-runs) (ran-nth rs 3) (quote "test262: 1 / 1 passed") (quote out))
      (smoke (quote native-wide-int) (ran-nth rs 4) (quote "281383346457382") (quote out))
      (smoke (quote native-wide-mask) (ran-nth rs 4) (quote "(4503599627370496 . 4503599627370496)") (quote out))
      (smoke (quote overflow-while-collecting) (ran-nth rs 5) (quote "overflow while collecting ok") (quote out))
      (smoke (quote collect-under-marks) (ran-nth rs 6) (quote "vm problems still possible: 0 of ") (quote out))
      (smoke (quote lua-p1-arguments) (ran-nth rs 10) (quote "lua args ok") (quote out))
      (smoke (quote wasi-suite) (ran-nth rs 11) (quote "wasi suite ok: 72 programs\nwasi suite ok: 72 programs")
        (quote out))
      (smoke (quote kept-printed) (ran-nth rs 7) (quote "kept functions print the same") (quote out))
      (smoke (quote first-start) (ran-nth rs 12) (quote "a first start ends well") (quote out))
      (smoke (quote lua-arguments) (ran-nth rs 9) (quote "lua args ok") (quote out))
      (smoke (quote js-empty-pipe) (ran-nth rs 9) (quote "js empty pipe ok") (quote out))
      (smoke (quote closure-beside-value) (ran-nth rs 8) (quote "(46 45 20)") (quote out)))
    (show-verdicts (SHOW-WORDS) (drop rs 13))))
(define (show-verdicts ws rs) (-> ((seq ShowWord) (seq Ran)) (seq Law)) (verdicts-by show-smoke ws rs))
(define (show-smoke w r) (-> (ShowWord Ran) Law)
  (match w
    ((ShowWord k f)
     (if (%eq? k (quote p1-image))
       (line-map-law (%symcat (quote lines-of-) (if (ends? ".lua" f) (quote lua) (quote js))) r)
       (smoke (%symcat (quote show-) (%symcat k (if (ends? ".lua" f) (quote -lua) (quote -qc)))) r "" (quote out))))))
(define (line-map-law name r) (-> (sym Ran) Law)
  (Law name
    (if (ran? r)
      (let* ((path (%symcat (last-text (out-of r)) ".lines"))
             (rows (one-in (text-or-empty (%sys-read path))))
             (seen
               (fold (fn (row bits) (%or bits (case (kid row 1) ((3) 1) ((4) 2) ((8) 4) (else 0)))) 0 (all-kids rows))))
        (if (= seen 7) #t (%symcat "missing source lines in " path)))
      (outcome r))))
(define (stream-of r at) (if (%eq? at (quote err)) (err-of r) (out-of r)))
(define (aot-rows r) (-> (Ran) (seq Law))
  (list (smoke (quote aot-lua-runs-alone) r (quote "aot lua ok") (quote out))
    (smoke (quote aot-js-runs-alone) r (quote "aot js ok") (quote out))
    (smoke (quote aot-node-runs-alone) r (quote "> ONE --version,x\n> aot node ok\naot node exit 3") (quote out))
    (smoke (quote aot-prints-as-node-does) r (quote "aot console ok") (quote out))
    (smoke (quote aot-logs-as-node-does-and-two-need-no-node) r (quote "aot logs 0 2") (quote out))
    (smoke (quote aot-node-globals-run-alone) r (quote "aot global ok") (quote out))
    (smoke (quote js-readline-answers-as-node-does) r (quote "js readline ok") (quote out))
    (smoke (quote aot-ts-modules-run-alone) r (quote "aot ts ok") (quote out))
    (smoke (quote js-other-folder) r (quote "other folder ok") (quote out))
    (smoke (quote js-homes-answer-alike) r (quote "js homes ok") (quote out))
    (smoke (quote js-many-modules) r (quote "many modules ok") (quote out))
    (smoke (quote js-own-data) r (quote "own data ok\nown data ok") (quote out))))
(define (aot-laws) (-> () (seq Law))
  (aot-rows
    (run-one
      (list "sh" "-c"
        (cat
          (list (qx)
            " build-dev && sh tests/js-packages.sh && sh tests/js-other-folder.sh && sh tests/js-homes.sh && python3 \
             tests/js-home.py && python3 tests/js-readline.py"
            (AOT-SMOKE)))))))
(define (smoke name r needle at) (-> (sym Ran sym sym) Law)
  (Law name
    (if (if (ran? r) (if (< 0 (%byte-len (text-or-empty (stream-of r at)))) (has-text? needle (stream-of r at)) #f) #f)
      #t
      (cat (list (quote "printed ") (shorten (out-of r)) (quote " ") (shorten (err-of r)))))))
(define (CRASH-JOBS)
  (quote ((sh -c "echo testing; exit 1")
          (sh -c "printf 'testing\nerror: segmentation fault'; exit 1")
          (sh -c "echo testing; kill -SEGV $$")
          (sh -c "while :; do :; done"))))
(define (CRASH-MS) 1000)
(define (crash-laws)
  (let ((rs (run-within (CRASH-JOBS) (CRASH-MS))))
    (list
      (Law (quote crash-counts-as-failed)
        (let ((bad (keep (fn (r) (if (crashed? r) (passes? (quote ok) (outcome r)) #t)) rs)))
          (if (%null? bad)
            #t
            (cat
              (list (itos (len bad)) (quote " of ") (itos (len rs)) (quote " crashing jobs passed: ")
                (shorten (%sys-show (outcome (%car bad))))))))))))
(define (changed-job change then) (-> (sym sym) (seq sym))
  (list "sh" "-c"
    (cat
      (list "T=$(mktemp -d) && cp -r qc $T/ && ln -s $PWD/target $T/target && " change " && cd $T && " (qx) " " then
        "; R=$?; cd /; rm -rf $T; exit $R"))))
(define (unbound-laws) (-> () (seq Law))
  (let ((rs
          (spawn
            (list
              (changed-job "echo '(define (unbound-law-probe n) (each-int-gone n))' >> $T/qc/kernel/grow.qc"
                "show alone mix")
              (changed-job (sh-sed-file "s/(hm-or stands x NO-ROW)/NO-ROW/" "$T/qc/kernel/print-known.qc")
                "show alone printer")
              (changed-job (sh-sed-file "s/(all-kids (kid facts 2))/(quote ())/" "$T/qc/qx/c-print.qc")
                "show c qc/qx/check/jones/02-fib.qc"))
            (HANG-MS))))
    (refusal-laws
      (quote (("unbound-name-refused-in-mix" "each-int-gone is bound nowhere"
                "a mix file that calls a name nothing binds was built: ")
              ("value-without-a-fact-refused-by-the-printer" "no-kind printer"
                "machine code was printed for values whose facts were lost: ")
              ("value-without-a-kind-refused-by-the-c-printer" "value-without-a-kind"
                "C was printed for values whose kinds were lost: ")))
      rs)))
(define (refusal-laws ws rs) (-> ((seq (seq sym)) (seq Ran)) (seq Law))
  (if (if (pair? ws) (pair? rs) #f)
    (let ((w (%car ws)) (r (%car rs)))
      (%cons
        (Law (text-in w 0)
          (if (if (= (status-of r) 0) #f (has-text? (text-in w 1) (cat (list (out-of r) (err-of r)))))
            #t
            (cat (list (text-in w 2) (shorten (err-of r))))))
        (refusal-laws (%cdr ws) (%cdr rs))))
    (quote ())))
(define (rust-ops)
  (concat-map
    (fn (l)
      (let ((t (text l)))
        (let ((a (%find t "(\"%" 0)))
          (if (if (< -1 a) (all-blank? t a) #f)
            (let ((b (%find t "\"" (+ a 2)))) (list (%slice t (+ a 2) b)))
            (quote ())))))
    (split-lines (bytes (%sys-read (quote src/ops.rs))))))
(define (all-blank? t n) (if (= n 0) #t (if (= (%symbyte t (- n 1)) 32) (all-blank? t (- n 1)) #f)))
(define (op-row-laws)
  (let* ((rows (text (bytes (%sys-read (quote qc/kernel/ops.qc)))))
         (missing (keep (fn (o) (< (%find rows (cat (list "(" o " ")) 0) 0)) (rust-ops))))
    (list
      (Law (quote every-op-has-a-type-row)
        (if (%null? missing)
          #t
          (cat (list (quote "ops with no row in ops.qc OPS, so their results are untyped: ") (%sys-show missing))))))))
