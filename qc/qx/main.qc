; qx: the developer's command line, one QC program on the kernel. The seed (src/bin/qx/main.rs) expands
; this file with surface.qc and runs it with (%sys-args) = (EXE ROOT COMMAND ARG...). Every command is a
; row of COMMANDS; a program qx runs is data handed to %sys-eval, which runs it in a heap of its own and
; keeps its value in a slot, so a large term (an expansion) stays out of this heap between runs.
;
;   qx check [WORD...]           every check (qc/qx/check/): WORDs pick corpora or tiers
;   qx build [OUT]               the quench binary (qc/qx/build.qc)
;   qx qc FILE|DIR [ARGS...]     a surface-QC program (a folder: its .qc files in name order), as bytecode
;   qx job TIER KIND FILE [ARG...] one program on one tier: its outcome (a job of qx check)
;   qx kernel|kq-run FILE        a KQ program as bytecode: its value
;   qx kq-surf FILE...           surface QC files as one program, expanded and run
;   qx kq-clif FILE / kq-forms FILE  a KQ program as machine code / its machine forms
;   qx kq-image FILE OUT / kq-native IMAGE ARGS...  its machine-code image / an image run as quench runs it
;   qx parse [--root DIR] LANG FILE  a file's tree from the QC front end (qc/kernel/syntax/)
;   qx parse-diff [--root DIR] LANG ORACLE FILE|@LIST...  those trees against the oracle's
;   qx jstree FILE.js / kq-js FILE.js  a script's tree / the script on the kernel: its output
;   qx kq-lua FILE.lua [ARGS...] / kq-p1 FILE.lua  a Lua chunk on the kernel / its P1 residual
;   qx prof COMMAND ARG...       the command, with the instructions of each QC function counted

; ---- lists and text
(define (not x) (if x #f #t))
(define (map f xs) (if (%null? xs) (quote ()) (%cons (f (%car xs)) (map f (%cdr xs)))))
(define (keep f xs) (if (%null? xs) (quote ()) (if (f (%car xs)) (%cons (%car xs) (keep f (%cdr xs))) (keep f (%cdr xs)))))
(define (each f xs) (if (%null? xs) 0 (begin (f (%car xs)) (each f (%cdr xs)))))
(define (rev xs acc) (if (%null? xs) acc (rev (%cdr xs) (%cons (%car xs) acc))))
(define (append xs ys) (rev (rev xs (quote ())) ys))
(define (concat xss) (rev (fold-rev xss (quote ())) (quote ())))
(define (fold-rev xss acc) (if (%null? xss) acc (fold-rev (%cdr xss) (rev (%car xss) acc))))
(define (take xs n) (if (if (%null? xs) #t (= n 0)) (quote ()) (%cons (%car xs) (take (%cdr xs) (- n 1)))))
(define (drop xs n) (if (if (%null? xs) #t (= n 0)) xs (drop (%cdr xs) (- n 1))))
(define (count xs n) (if (%null? xs) n (count (%cdr xs) (+ n 1))))
(define (bytes s) (let loop ((i (- (%byte-len s) 1)) (acc (quote ()))) (if (< i 0) acc (loop (- i 1) (%cons (%symbyte s i) acc)))))
(define (text bs) (%symbytes bs))
; the strings xs joined, neighbours first so a long list costs n log n bytes
(define (cat xs) (if (%null? xs) "" (if (%null? (%cdr xs)) (%car xs) (cat (cat-pairs xs)))))
(define (cat-pairs xs) (if (if (%null? xs) #t (%null? (%cdr xs))) xs (%cons (%symcat (%car xs) (%car (%cdr xs))) (cat-pairs (%cdr (%cdr xs))))))
(define (digits n acc) (if (< n 10) (%cons (+ 48 n) acc) (digits (/ n 10) (%cons (+ 48 (%rem n 10)) acc))))
(define (itos n) (if (< n 0) (%symcat "-" (itos (- 0 n))) (text (digits n (quote ())))))
(define (prefix? p xs) (if (%null? p) #t (if (%null? xs) #f (if (= (%car p) (%car xs)) (prefix? (%cdr p) (%cdr xs)) #f))))
(define (ends? s x) (let ((n (%byte-len s)) (m (%byte-len x))) (if (< m n) #f (same-from? s x 0 (- m n) n))))
(define (same-from? s x i j n) (if (= i n) #t (if (= (%symbyte s i) (%symbyte x j)) (same-from? s x (+ i 1) (+ j 1) n) #f)))
(define (starts? s x) (if (< (%byte-len x) (%byte-len s)) #f (same-from? s x 0 0 (%byte-len s))))
; the index of needle in hay from i, or -1
(define (find-text needle hay i) (%find hay needle i))
(define (has-text? needle hay) (not (= (%find hay needle 0) -1)))
(define (slice s i j) (%slice s i j))
(define (nl) (text (quote (10))))
(define (tab) (text (quote (9))))
; the lines of s, the last one's newline optional
(define (lines-of s) (rev (lines-from s 0 (quote ())) (quote ())))
(define (lines-from s i acc)
  (if (< i (%byte-len s)) (let ((j (%find s (nl) i))) (if (< j 0) (%cons (%slice s i (%byte-len s)) acc) (lines-from s (+ j 1) (%cons (%slice s i j) acc)))) acc))
(define (say xs) (%sys-out 1 (%symcat (cat xs) (nl))))
(define (out s) (%sys-out 1 s))
(define (err xs) (%sys-out 2 (%symcat (cat xs) (nl))))
(define (fail msg) (begin (err (list "qx: " msg)) (%exit 1)))

; ---- the tree and its files
(define (EXE) (%car (%sys-args)))
(define (ROOT) (%car (%cdr (%sys-args))))
(define (WORDS) (%cdr (%cdr (%sys-args))))
(define (in-root p) (cat (list (ROOT) "/" p)))
(define (read-text f) (let ((t (%sys-read f))) (if (%null? t) (fail (cat (list f ": cannot read"))) t)))
(define (forms-of f) (%sys-parse (read-text f)))
; a program: a file, or a folder's .qc files in name order
(define (program-files path)
  (let ((names (%sys-list path)))
    (if (%null? names) (list path) (map (fn (n) (cat (list path "/" n))) (keep (fn (n) (ends? ".qc" n)) names)))))
(define (in-roots ps) (map in-root ps))

; ---- running programs: each is data, run in a heap of its own; its value stays in a slot
(define (kept n) (list (quote %sys-kept) n))
(define (quoted x) (list (quote quote) x))
; runs term on tier into slot: the slot's kept term, or the failure
(define (run! tier term slot) (if (%sys-eval tier term slot) (kept slot) (fail (cat (list (itos slot) " " (%sys-value slot))))))
(define (value-of tier term slot) (begin (run! tier term slot) (%sys-value slot)))
; the outcome of a run as a job prints it: its value as text, or error: MESSAGE
(define (outcome tier term slot) (if (%sys-eval tier term slot) (%sys-text (%sys-value slot)) (%symcat "error: " (%sys-value slot))))
; a form kept in slot: the one form of a root file (surface.qc, eval.qc), read once per run
(define (form! path slot) (begin (load! (list (in-root path)) (quote ()) slot) (run! (quote bc) (list (quote %car) (quoted (kept slot))) slot)))
(define (load! files extra slot) (if (%sys-load files extra slot) (kept slot) (fail (%sys-value slot))))
; the KQ term of the surface program files + extra (forms), expanded by surface.qc, kept in slot
(define (expand! files extra slot)
  (begin (load! files extra 13) (expand-kept! slot)))
(define (expand-kept! slot)
  (begin (if (%null? (%sys-value 14)) (begin (form! "qc/kernel/surface.qc" 12) (run! (quote bc) (quoted #t) 14)) 0)
         (run! (quote bc) (list (list (quote fn) (quote (expand)) (list (quote expand) (quoted (kept 13)))) (kept 12)) slot)))
; the same, once the program passes slow.qc's rules
(define (checked-expand! files extra slot) (begin (load! files extra 13) (check-slow! files) (expand-kept! slot)))
; the same for a text that doesn't depend on the program run (a runtime, a parser): kept on disk by the hash of
; its files, extra and the expander, so it is expanded once per change of its sources; name names it, so a new
; hash replaces the old file
(define (EXPANDED) (in-root "target/qx-expand"))
(define (expand-once! name files extra slot)
  (let* ((key (itos (%rem (+ (* 31 (hashes (append (in-roots (%cons (quote qc/kernel/surface.qc) (RULE-FILES))) files) 7)) (%hash (%sys-show extra))) 140737488355327)))
         (file (cat (list (EXPANDED) "/" name "." key ".kq"))))
    (if (%sys-load (list file) #f slot) (kept slot)
        (begin (checked-expand! files extra slot)
               (each (fn (n) (if (starts? (%symcat name ".") n) (%sys-remove (cat (list (EXPANDED) "/" n))) #f)) (%sys-list (EXPANDED)))
               (%sys-run (list (list "mkdir" "-p" (EXPANDED))) 10000)
               (if (%sys-save slot file) (kept slot) (fail (%symcat "cannot write " file)))))))

; ---- slow.qc's rules: a program's definitions are checked once per change of them or of the rules
(define (CHECKED) (in-root "target/qx-slow-checked"))
(define (RULE-FILES) (quote ("qc/kernel/lib/table.qc" "qc/kernel/words.qc" "qc/kernel/facts.qc" "qc/kernel/slow.qc")))
(define (defines forms) (keep (fn (f) (if (%null? f) #f (if (%eq? (%kind f) (quote list)) (%eq? (%car f) (quote define)) #f))) forms))
; the program in slot 13, read from files, passes the rules: once per change of its files or the rules
(define (check-slow! files)
  (let* ((key (itos (hashes (append (in-roots (RULE-FILES)) files) 7))) (record (%sys-read (CHECKED))))
    (if (if (%null? record) #f (has-text? (cat (list (nl) key (nl))) (%symcat (nl) record))) 0
        (let ((found (slow-violations)))
          (if (%null? found)
              (%sys-write (CHECKED) (cat (list (if (%null? record) "" record) key (nl))))
              (fail (refusal found files)))))))
(define (hashes fs h) (if (%null? fs) h (hashes (%cdr fs) (%rem (+ (* h 31) (%hash (read-text (%car fs)))) 140737488355327))))
; the violations of the program in slot 13: slow-check (expanded into slot 9 once per run, slot 10 marks it),
; applied to the KQ term of the program (expanded into slot 15)
(define (slow-violations)
  (begin (if (%null? (%sys-value 10))
             (begin (run! (quote bc) (quoted (kept 13)) 11)
                    (expand! (in-roots (RULE-FILES)) (list (quote slow-check)) 9) (run! (quote bc) (quoted #t) 10)
                    (run! (quote bc) (quoted (kept 11)) 13))
             0)
         (expand-kept! 15)
         (value-of (quote bc) (list (kept 9) (quoted (kept 15))) 8)))
(define (refusal found files)
  (cat (%cons "slow QC refused (qc/kernel/LAWS.md):" (map (fn (v) (let ((f (%car v)) (r (%car (%cdr v))) (w (%car (%cdr (%cdr v)))) (x (%car (%cdr (%cdr (%cdr v))))))
                                                                (cat (list (nl) "  " (place f files) ": " (%sys-text r) " in " (%sys-text f) ": " (%sys-text w) "; fix: " (%sys-text x)))))
                                                       found))))
; the file and line under qc/ that defines name
(define (place name files)
  (let ((hit (find-def (cat (list "(define (" (%sys-text name) " ")) (append files (map in-root (qc-files "qc"))))))
    (if hit hit "program")))
(define (qc-files dir)
  (concat (map (fn (n) (let ((p (cat (list dir "/" n)))) (if (ends? ".qc" n) (list p) (if (has-text? "." n) (quote ()) (qc-files p)))))
               (%sys-list (in-root dir)))))
(define (find-def needle files)
  (if (%null? files) #f
      (let* ((t (%sys-read (%car files))) (at (if (%null? t) -1 (find-text needle t 0))))
        (if (< at 0) (find-def needle (%cdr files)) (cat (list (%car files) ":" (itos (+ 1 (newlines t at 0 0)))))))))
(define (newlines t at i n) (if (= i at) n (newlines t at (+ i 1) (if (= (%symbyte t i) 10) (+ n 1) n))))

; ---- front ends: a language's grammar files and entry, its parser expanded into a slot
; a language's row: (FILES ENTRY)
(define (lang-row lang)
  (case lang
    ((qc) (quote (("qc/kernel/syntax/core.qc" "qc/kernel/syntax/qc.qc") qc-parse)))
    ((lua) (quote (("qc/kernel/syntax/core.qc" "qc/kernel/syntax/lua.qc") lua-parse)))
    ((js) (quote (("qc/kernel/lib/table.qc" "qc/kernel/syntax/core.qc" "qc/kernel/syntax/js-lex.qc" "qc/kernel/syntax/js-regex.qc" "qc/kernel/syntax/js-regex-class.qc" "qc/kernel/syntax/js.qc") js-parse)))
    ; the JS front end as the runtime binds it: the script parser and the RegExp pattern parser, one grammar
    ((js-front) (quote (("qc/kernel/lib/table.qc" "qc/kernel/syntax/core.qc" "qc/kernel/syntax/js-lex.qc" "qc/kernel/syntax/js-regex.qc" "qc/kernel/syntax/js-regex-class.qc" "qc/kernel/syntax/js.qc") (%cons js-parse js-regex-parse))))
    (else (fail (cat (list "no language " lang))))))
; the parser of lang from the tree root, into slot
(define (parser! lang root slot)
  (let* ((row (lang-row lang)) (files (map (fn (f) (cat (list root "/" f))) (%car row))) (entry (list (%car (%cdr row)))))
    (if (%eq? root (ROOT)) (expand-once! (%symcat "parser-" lang) files entry slot) (expand! files entry slot))))
; whether a source is a module: a .mjs name, or flags: [... module ...] in Test262 front matter
(define (module? src name)
  (if (ends? ".mjs" name) #t
      (let ((a (find-text "/*---" src 0)))
        (if (< a 0) #f (let ((b (find-text "---*/" src a))) (has-flag-line? (lines-of (slice src a (if (< b 0) (%byte-len src) b)))))))))
(define (has-flag-line? ls) (if (%null? ls) #f (let ((l (%car ls))) (if (if (has-text? "flags:" l) (has-text? "module" l) #f) #t (has-flag-line? (%cdr ls))))))
; the tree of the file named name (text src) by the parser in slot p, into slot: #t, or #f and the error kept
(define (tree! p src name slot)
  (let ((ok (%sys-eval (quote bc) (list (kept p) (list (quote %symbytes) (quoted (bytes src))) (list (quote %symbytes) (quoted (bytes name))) (quoted (if (module? src name) (quote module) (quote script)))) slot)))
    (if ok (let ((v (%sys-value slot))) (if (if (%eq? (%kind v) (quote list)) (%eq? (%car v) (quote error)) #f) (begin (%sys-eval (quote bc) (quoted (%sys-text (%cdr v))) slot) #f) #t)) #f)))
(define (tree-or-fail p src name slot) (if (tree! p src name slot) (kept slot) (fail (%sys-value slot))))
; a chunk's text as Lua loads it: a first line that starts with '#' is left out, its newline kept (lines keep their numbers)
(define (chunk-src src) (if (%eq? (%symbyte src 0) 35) (text (drop-line (bytes src))) src))
(define (drop-line bs) (if (%null? bs) bs (if (%eq? (%car bs) 10) bs (drop-line (%cdr bs)))))
(define (file-tree! lang file slot) (begin (parser! lang (ROOT) 1) (tree-or-fail 1 (chunk-src (read-text file)) file slot)))
; a text argument as the command line gives it: a string literal reads as (quote TEXT)
(define (quoted-text x) (if (%eq? (%kind x) (quote list)) (%car (%cdr x)) x))
; the same, with the text pre put before the file's text on its first line (no newline: the lines keep their numbers)
(define (file-tree-pre! lang file pre slot) (begin (parser! lang (ROOT) 1) (tree-or-fail 1 (cat (list pre " " (chunk-src (read-text file)))) file slot)))

; ---- languages as terms
; the shared cores: lang.qc, then qc/kernel/lib/*.qc (f64.qc first), then the language's files
(define (spec-files files)
  (in-roots (append (%cons "qc/kernel/lang.qc" (%cons "qc/kernel/lib/f64.qc"
                     (map (fn (n) (cat (list "qc/kernel/lib/" n))) (keep (fn (n) (if (ends? ".qc" n) (not (%eq? n "f64.qc")) #f)) (%sys-list (in-root "qc/kernel/lib"))))))
                    files)))
(define (LUA-FILES) (quote ("qc/kernel/lua-num.qc" "qc/kernel/lua-pat.qc" "qc/kernel/lua.qc" "qc/kernel/lua-stmt.qc" "qc/kernel/lua-table.qc" "qc/kernel/lua-iter.qc" "qc/kernel/lua-lib.qc" "qc/kernel/lua-require.qc" "qc/kernel/lua-str.qc")))
; js.qc, then every qc/kernel/js-*.qc in name order
(define (JS-FILES) (%cons "qc/kernel/js.qc" (map (fn (n) (cat (list "qc/kernel/" n))) (keep (fn (n) (if (starts? "js-" n) (ends? ".qc" n) #f)) (%sys-list (in-root "qc/kernel"))))))
(define (LUA-ARGS) (quote (1 1 1)))
; the Lua term around files (forms over the Lua language), its parser bound as lua-parser-fn
(define (lua-term! files more)
  (begin (parser! (quote lua) (ROOT) 3) (checked-expand! (append (spec-files (LUA-FILES)) files) more 4)
         (list (list (quote fn) (quote (lua-parser-fn)) (kept 4)) (kept 3))))
; a chunk's run: the runtime's entry (expanded once, slot 4) applied to the tree and the arguments
(define (lua-run-term tree args)
  (begin (parser! (quote lua) (ROOT) 3)
         (expand-once! "lua-run-p" (spec-files (LUA-FILES)) (quote ((fn (lua-tree lua-args) (lua-run-p lua-parser-fn lua-tree lua-args)))) 4)
         (list (list (quote fn) (quote (lua-parser-fn)) (list (kept 4) (quoted tree) (quoted args))) (kept 3))))
; a chunk's term with argv free, the subject of P1 (the entry in slot 16)
(define (lua-free tree)
  (begin (expand-once! "lua-run-argv" (spec-files (LUA-FILES)) (quote ((fn (lua-tree) (lua-run lua-tree argv)))) 16)
         (list (kept 16) (quoted tree))))
; the JS term around files, its front end bound as js-parser-fn (eval and Function parse with it) and
; js-regex-parse (RegExp)
(define (js-front run) (list (list (quote fn) (quote (front)) (list (list (quote fn) (quote (js-parser-fn js-regex-parse)) run) (quote (%car front)) (quote (%cdr front)))) (kept 3)))
(define (js-term! files more) (begin (parser! (quote js-front) (ROOT) 3) (checked-expand! (append (spec-files (JS-FILES)) files) more 4) (js-front (kept 4))))
(define (js-term tree)
  (begin (parser! (quote js-front) (ROOT) 3)
         (expand-once! "js-run-p" (spec-files (JS-FILES)) (quote ((fn (js-tree) (js-run-p js-parser-fn js-tree)))) 4)
         (js-front (list (kept 4) (quoted tree)))))
; the mix of term with nothing static, into slot
(define (mix! term slot)
  (begin (expand! (in-roots (quote ("qc/kernel/words.qc" "qc/kernel/spec.qc" "qc/kernel/clean.qc" "qc/kernel/rules.qc" "qc/kernel/facts.qc" "qc/kernel/bta.qc"))) (list (quote mix)) 6)
         (let ((r (value-of (quote bc) (list (quote let) (list (list (quote mix) (kept 6))) (list (quote mix) (quoted term) (quote (quote ())))) slot)))
           (if (if (%eq? (%kind r) (quote list)) (%eq? (%car r) (quote mix-error)) #f) (%symcat "error: " (%sys-text (%cdr r))) #f))))
(define (with-argv args term) (list (quote let) (list (list (quote argv) (quoted args))) term))

; ---- qx job TIER KIND FILE [ARG...]
; FILE as KIND: its term (data, or a kept slot) and, for a Lua chunk, its term with argv free (slot 5)
; the library the laws file (qc/kernel/laws.qc) is expanded after: every qc/kernel/lib file, in dependency order
(define (LIB-FILES)
  (map (fn (n) (cat (list "qc/kernel/lib/" n ".qc"))) (quote (list table f64 math num-text text sort sbig calendar uni-data uni-index re))))
(define (job-term kind file args)
  (case kind
    ((kq) (begin (load! (list file) (quote ()) 4) (run! (quote bc) (list (quote %car) (quoted (kept 4))) 4)))
    ((surface) (checked-expand! (list file) (quote ()) 4))
    ((laws) (checked-expand! (append (in-roots (LIB-FILES)) (list file)) (quote ()) 4))
    ((lua) (lua-run-term (file-tree! (quote lua) file 2) args))
    ((lua-pre) (lua-run-term (file-tree-pre! (quote lua) file (quoted-text (%car args)) 2) (%cdr args)))
    ((js) (js-term (file-tree! (quote js) file 2)))
    ((lua-main) (lua-term! (list file) (quote ())))
    ((js-main) (js-term! (list file) (quote ())))
    ((random) (let ((all (value-of (quote bc) (expand! (list (in-root "qc/kernel/gen.qc")) (quote ()) 2) 2))) (quoted-nth all (%sys-parse file))))
    (else (fail (cat (list "no kind " kind))))))
(define (quoted-nth xs ns) (let ((i (%car ns))) (let walk ((xs xs) (i i)) (if (%null? xs) (fail "random: no such program") (if (= i 0) (%car xs) (walk (%cdr xs) (- i 1)))))))
; lua-pre: given is the preamble text, then the Lua arguments (LUA-ARGS when there are none)
(define (job tier kind file given)
  (let ((args (if (if (%eq? kind (quote lua)) (%null? given) #f) (LUA-ARGS)
                  (if (if (%eq? kind (quote lua-pre)) (%null? (%cdr given)) #f) (%cons (%car given) (LUA-ARGS)) given))))
    (if (if (%eq? tier (quote clif)) (case kind ((lua js) #t) (else #f)) #f) (native-main kind file args) (job-on tier kind file args))))
; a Lua chunk or JS script on the clif tier: its language's image run on FILE and ARGS, as quench runs it
(define (native-main lang file args) (outcome (quote native) (%cons (main-image lang) (%cons file (map (fn (a) (%sys-text a)) args))) 7))
; the machine-code image of qc/qx/LANG-main.qc (the runtime and parser, reading the program at run time),
; kept in the tree's target/qx-image/ by the hash of its sources and of qx, so it follows edits of the QC it
; is made of; the first job to need it makes it under a lock
(define (IMAGES) (in-root "target/qx-image"))
(define (image-sources lang)
  (append (in-roots (list "qc/kernel/surface.qc" "qc/kernel/slow.qc" "qc/kernel/lib/table.qc" (cat (list "qc/qx/" lang "-main.qc"))))
          (append (map (fn (f) (in-root f)) (%car (lang-row (if (%eq? lang "js") (quote js-front) lang))))
                  (spec-files (if (%eq? lang "js") (JS-FILES) (LUA-FILES))))))
(define (main-image lang)
  (let* ((key (itos (%rem (+ (* 31 (hashes (image-sources lang) 7)) (%sys-mtime (EXE))) 140737488355327)))
         (img (cat (list (IMAGES) "/" lang "-main." key ".img"))) (fresh (fn () (< 0 (%sys-mtime img)))))
    (if (fresh) img
        (begin (%sys-run (list (list "mkdir" "-p" (IMAGES))) 10000)
               (%sys-lock (cat (list (IMAGES) "/" lang ".lock")))
               (if (fresh) img
                   (let ((tmp (cat (list img ".tmp"))))
                     (begin (run! (quote image) (list tmp (job-term (%symcat lang "-main") (in-root (cat (list "qc/qx/" lang "-main.qc"))) (quote ()))) 7)
                            (if (%sys-rename tmp img) (begin (drop-stale lang (cat (list lang "-main." key ".img"))) img) (fail (%symcat "cannot write " img))))))))))
; removes the images of lang other than the file named keep
(define (drop-stale lang keep)
  (each (fn (n) (if (if (starts? (cat (list lang "-main.")) n) (if (%eq? n keep) #f #t) #f) (%sys-remove (cat (list (IMAGES) "/" n))) #f)) (%sys-list (IMAGES))))
(define (job-on tier kind file args)
  (let ((t (job-term kind file args)))
    (case tier
      ((cek bc) (outcome (quote bc) t 7))
      ((clif) (outcome (quote clif) t 7))
      ((data) (if (%sys-eval (quote bc) t 7) (%sys-show (%sys-value 7)) (%symcat "error: " (%sys-value 7))))
      ((meta) (begin (form! "qc/kernel/eval.qc" 6) (outcome (quote bc) (list (quote let) (list (list (quote run) (kept 6))) (list (quote run) (quoted t))) 7)))
      ((mix) (let ((e (mix! t 7))) (if e e (outcome (quote bc) (kept 7) 7))))
      ((p1) (let ((e (mix! (lua-free (kept 2)) 7))) (if e e (outcome (quote bc) (with-argv args (kept 7)) 7))))
      ((residual) (let ((e (mix! (lua-free (kept 2)) 7))) (if e e (%sys-show (value-of (quote bc) (quoted (kept 7)) 7)))))
      ((term) (%sys-show (value-of (quote bc) (quoted t) 7)))
      ((free) (%sys-show (value-of (quote bc) (quoted (lua-free (kept 2))) 7)))
      (else (fail (cat (list "no tier " tier)))))))

; ---- the commands: (NAME USAGE RUN), RUN a function of the words after the name
(define (one ws usage) (if (if (%null? ws) #f (%null? (%cdr ws))) (%car ws) (fail (%symcat "usage: qx " usage))))
(define (cmd-qc ws)
  (if (%null? ws) (fail "usage: qx qc FILE [ARGS...]")
      (begin (checked-expand! (program-files (%car ws)) (quote ()) 0)
             (%sys-set-args (%cons (EXE) (%cdr ws)))
             (let ((v (value-of (quote bc) (kept 0) 1))) (if (%eq? v 0) 0 (fail (%sys-text v)))))))
(define (in-root-qc file ws) (begin (if (%sys-cd (ROOT)) 0 (fail "cannot enter the tree")) (cmd-qc (%cons file ws))))
(define (cmd-check ws) (in-root-qc "qc/qx/check/" ws))
(define (cmd-build ws) (let ((t0 (%sys-clock))) (begin (in-root-qc "qc/qx/build.qc" ws) (err (list "built in " (itos (- (%sys-clock) t0)) " ms")))))
(define (cmd-job ws)
  (if (if (%null? ws) #t (if (%null? (%cdr ws)) #t (%null? (%cdr (%cdr ws))))) (fail "usage: qx job TIER KIND FILE [ARGS...]")
      (out (job (%car ws) (%car (%cdr ws)) (%car (%cdr (%cdr ws))) (map (fn (a) (%car (%sys-parse a))) (%cdr (%cdr (%cdr ws))))))))
(define (kq-file! f) (begin (load! (list f) (quote ()) 4) (run! (quote bc) (list (quote %car) (quoted (kept 4))) 4)))
(define (cmd-kernel ws) (say (list (%sys-text (value-of (quote bc) (kq-file! (one ws "kq-run FILE")) 0)))))
(define (cmd-surf ws) (say (list (%sys-text (value-of (quote bc) (checked-expand! ws (quote ()) 0) 1)))))
(define (cmd-clif ws) (say (list (%sys-text (value-of (quote clif) (kq-file! (one ws "kq-clif FILE")) 0)))))
(define (cmd-image ws)
  (if (if (%null? ws) #t (%null? (%cdr ws))) (fail "usage: qx kq-image FILE OUT") (run! (quote image) (list (%car (%cdr ws)) (kq-file! (%car ws))) 0)))
; qx kq-native IMAGE ARGS...: the image run as the quench seed runs a program, IMAGE ARGS... its %sys-args
(define (cmd-native ws)
  (if (%null? ws) (fail "usage: qx kq-native IMAGE [ARGS...]")
      (let ((v (value-of (quote native) ws 0))) (if (if (%eq? (%kind v) (quote list)) (%eq? (%car v) (quote error)) #f) (fail (%sys-text (%cdr v))) (out (%sys-text v))))))
(define (cmd-forms ws) (say (list (%sys-text (value-of (quote forms) (kq-file! (one ws "kq-forms FILE")) 0)))))
; [--root DIR] before the words: the tree the grammar is read from
(define (root-of ws) (if (if (%null? ws) #f (%eq? (%car ws) "--root")) (%car (%cdr ws)) (ROOT)))
(define (after-root ws) (if (if (%null? ws) #f (%eq? (%car ws) "--root")) (%cdr (%cdr ws)) ws))
(define (cmd-parse ws)
  (let ((r (after-root ws)))
    (if (if (%null? r) #t (if (%null? (%cdr r)) #t (not (%null? (%cdr (%cdr r)))))) (fail "usage: qx parse [--root DIR] LANG FILE")
        (begin (parser! (%car r) (root-of ws) 1)
               (say (list (%sys-show (value-of (quote bc) (quoted (tree-or-fail 1 (read-text (%car (%cdr r))) (%car (%cdr r)) 2)) 3))))))))
(define (cmd-jstree ws) (let ((f (one ws "jstree FILE.js"))) (say (list (%sys-show (value-of (quote bc) (quoted (file-tree! (quote js) f 2)) 3))))))
(define (cmd-js ws)
  (let ((f (one ws "kq-js FILE.js"))) (begin (out (%sys-text (value-of (quote bc) (js-term (file-tree! (quote js) f 2)) 5))) (err (list "alloc " (itos (%sys-allocated)) " words")))))
(define (cmd-lua ws)
  (if (%null? ws) (fail "usage: qx kq-lua FILE.lua [ARGS...]")
      (let* ((t0 (%sys-clock)) (tree (file-tree! (quote lua) (%car ws) 2)) (t1 (%sys-clock))
             (term (lua-run-term tree (map (fn (a) (%car (%sys-parse a))) (%cdr ws)))) (t2 (%sys-clock))
             (ok (%sys-eval (quote bc) term 5)) (t3 (%sys-clock)) (v (%sys-value 5)))
        (begin (err (list "parse " (itos (- t1 t0)) " ms expand " (itos (- t2 t1)) " ms run " (itos (- t3 t2)) " ms alloc " (itos (%sys-allocated)) " words"))
               (if (not ok) (fail v)
                   (if (if (%eq? (%kind v) (quote list)) (%eq? (%car v) (quote error)) #f) (fail (%sys-text (%cdr v))) (out (%sys-text v))))))))
(define (cmd-p1 ws)
  (let* ((f (one ws "kq-p1 FILE.lua")) (t0 (%sys-clock)))
    (begin (file-tree! (quote lua) f 2)
           (let ((e (mix! (lua-free (kept 2)) 7)))
             (begin (err (list "mix " (itos (- (%sys-clock) t0)) " ms"))
                    (if e (fail e) (say (list (%sys-show (with-argv (LUA-ARGS) (value-of (quote bc) (quoted (kept 7)) 7)))))))))))
; prof: the command with every kernel run counted; the top functions by instructions, on stderr
; -n N first: each run stops after N instructions (a run that does not end)
(define (cmd-prof given)
  (let* ((n? (if (%null? given) #f (%eq? (%car given) "-n"))) (ws (if n? (%cdr (%cdr given)) given)))
    (begin (%sys-count #t (if n? (%car (%sys-parse (%car (%cdr given)))) #f)) (dispatch ws) (%sys-count #f 11) (prof-report))))
(define (prof-report)
  (begin
         (let* ((sums (by-name (sort-by-name (%sys-value 11)) (quote ()))) (top (take (sort-by-count sums) 40)) (total (sum-counts sums 0)))
           (begin (err (list "total " (itos total) " instructions in " (itos (count sums 0)) " functions"))
                  (each (fn (s) (err (list (itos (%car (%cdr s))) "  " (itos (%car (%cdr (%cdr s)))) " entries  "
                                           (itos (/ (%car (%cdr s)) (if (= 0 (%car (%cdr (%cdr s)))) 1 (%car (%cdr (%cdr s)))))) " per  " (%sys-text (%car s)))))
                        top)))))
(define (sum-counts ss n) (if (%null? ss) n (sum-counts (%cdr ss) (+ n (%car (%cdr (%car ss)))))))
; adjacent rows of one name summed
(define (by-name rs acc)
  (if (%null? rs) (rev acc (quote ()))
      (let ((r (%car rs)))
        (if (if (%null? acc) #f (%eq? (%car (%car acc)) (%car r)))
            (by-name (%cdr rs) (%cons (list (%car r) (+ (%car (%cdr r)) (%car (%cdr (%car acc)))) (+ (%car (%cdr (%cdr r))) (%car (%cdr (%cdr (%car acc)))))) (%cdr acc)))
            (by-name (%cdr rs) (%cons r acc))))))
(define (sort-by-name rs) (msort (fn (a b) (not (text<? (%sys-text (%car b)) (%sys-text (%car a))))) rs))
(define (sort-by-count rs) (msort (fn (a b) (not (< (%car (%cdr a)) (%car (%cdr b))))) rs))
(define (text<? a b) (let loop ((i 0)) (let ((x (%symbyte a i)) (y (%symbyte b i))) (if (= x y) (if (< x 0) #f (loop (+ i 1))) (< x y)))))
; bottom-up: runs of one, merged in neighbouring pairs until one is left
(define (msort le xs) (if (%null? xs) xs (merge-runs le (map (fn (x) (list x)) xs))))
(define (merge-runs le rs) (if (%null? (%cdr rs)) (%car rs) (merge-runs le (merge-pairs le rs))))
(define (merge-pairs le rs) (if (if (%null? rs) #t (%null? (%cdr rs))) rs (%cons (merge le (%car rs) (%car (%cdr rs))) (merge-pairs le (%cdr (%cdr rs))))))
(define (merge le a b) (if (%null? a) b (if (%null? b) a (if (le (%car a) (%car b)) (%cons (%car a) (merge le (%cdr a) b)) (%cons (%car b) (merge le a (%cdr b)))))))

;
; ---- qx parse-diff [--root DIR] LANG ORACLE FILE|@LIST...: each file's tree against the oracle's. The oracle is a
; file of PATH<TAB>TREE lines (TREE normalized as blank-sites does, or !error), PATH naming every file whose
; path ends with it; for QC it is `-` and the oracle is the seed reader. The files run in parts, one process
; each (parse-diff-part), each part with the oracle lines of its own files.
(define (PARTS) 8)
(define (cmd-parse-diff ws)
  (let* ((r (after-root ws)) (root (root-of ws)) (lang (%car r)) (oracle (%car (%cdr r)))
         (files (concat (map (fn (g) (if (starts? "@" g) (keep (fn (l) (< 0 (%byte-len l))) (lines-of (read-text (%slice g 1 (%byte-len g))))) (list g))) (%cdr (%cdr r)))))
         (t0 (%sys-clock)) (parts (deal files (PARTS))) (n (count files 0)))
    (begin
      (each (fn (k) (%sys-write (part-file lang k (quote list)) (cat (map (fn (f) (%symcat f (nl))) (part k parts))))) (range (PARTS)))
      (if (%eq? lang (quote qc)) 0 (oracle-parts! lang oracle parts))
      (%sys-run (map (fn (k) (list (EXE) "parse-diff-part" root lang (part-file lang k (quote list)) (if (%eq? lang (quote qc)) "-" (part-file lang k (quote oracle))))) (range (PARTS))) 3600000)
      (let* ((outs (map (fn (k) (%sys-result k 2)) (range (PARTS)))) (agree (sum-first outs 0))
             (fails (msort (fn (a b) (not (text<? b a))) (concat (map (fn (o) (%cdr (lines-of o))) outs))))
             (log (cat (list "/tmp/parse-diff-" lang "-" (tree-name root) ".txt"))))
        (begin (%sys-write log (cat (map (fn (f) (%symcat (fail-text f) (nl))) fails)))
               (each (fn (f) (say (list (fail-text f)))) (take fails 8))
               (say (list lang ": " (itos agree) " / " (itos n) " agree (" (itos (- (%sys-clock) t0)) " ms); every disagreement in " log))
               (if (%null? fails) 0 (fail (cat (list (itos (count fails 0)) " disagree")))))))))
(define (range n) (let loop ((i (- n 1)) (acc (quote ()))) (if (< i 0) acc (loop (- i 1) (%cons i acc)))))
(define (part-file lang k what) (cat (list "/tmp/qx-parse-diff-" lang "-" (itos k) "-" what ".txt")))
; xs dealt round-robin into n lists, as a block of n lists
(define (deal xs n) (let ((b (%alloc n))) (begin (each (fn (k) (%store b k (quote ()))) (range n)) (deal-into xs b 0 n) (each (fn (k) (%store b k (rev (%load b k) (quote ())))) (range n)) b)))
(define (deal-into xs b k n) (if (%null? xs) b (begin (%store b k (%cons (%car xs) (%load b k))) (deal-into (%cdr xs) b (%rem (+ k 1) n) n))))
(define (part k parts) (%load parts k))
(define (sum-first outs n) (if (%null? outs) n (sum-first (%cdr outs) (+ n (let ((l (lines-of (%car outs)))) (if (%null? l) 0 (%car (%sys-parse (%car l)))))))))
(define (tree-name root) (let ((ls (keep (fn (x) (< 0 (%byte-len x))) (split-text root "/")))) (if (%eq? root (ROOT)) "built" (if (%null? ls) "root" (%car (rev ls (quote ())))))))
(define (split-text s sep) (let loop ((i 0) (acc (quote ()))) (let ((j (%find s sep i))) (if (< j 0) (rev (%cons (%slice s i (%byte-len s)) acc) (quote ())) (loop (+ j 1) (%cons (%slice s i j) acc))))))
; a part's failure line NAME<TAB>OURS<TAB>THEIRS as the report prints it
(define (fail-text l) (let ((f (split-text l (tab)))) (cat (list (%car f) (nl) "  ours:   " (%car (%cdr f)) (nl) "  oracle: " (%car (%cdr (%cdr f)))))))
; each part's oracle lines: one pass over the oracle, each line kept for the file whose path ends with its key
(define (oracle-parts! lang oracle parts)
  (let* ((want (tbl-new 1024)) (bodies (%alloc (PARTS))) (o (read-text oracle)))
    (begin (each (fn (k) (begin (%store bodies k (quote ())) (each (fn (f) (each (fn (key) (tbl-put! want key k)) (suffixes f))) (part k parts)))) (range (PARTS)))
           (oracle-lines! o 0 want bodies)
           (each (fn (k) (%sys-write (part-file lang k (quote oracle)) (cat (%load bodies k)))) (range (PARTS))))))
(define (oracle-lines! o i want bodies)
  (if (< i (%byte-len o))
      (let* ((j (%find o (nl) i)) (e (if (< j 0) (%byte-len o) j)) (t (%find o (tab) i)) (k (if (if (< t 0) #f (< t e)) (tbl-get want (%slice o i t) -1) -1)))
        (begin (if (< k 0) 0 (%store bodies k (%cons (%slice o i (+ e 1)) (%load bodies k)))) (oracle-lines! o (+ e 1) want bodies)))
      0))
; a path and each of its tails after a /
(define (suffixes f) (%cons f (let loop ((i 0) (acc (quote ()))) (let ((j (%find f "/" i))) (if (< j 0) acc (loop (+ j 1) (%cons (%slice f (+ j 1) (%byte-len f)) acc)))))))
; qx parse-diff-part ROOT LANG LIST ORACLE: prints the count that agree, then one line per disagreement
(define (cmd-parse-diff-part ws)
  (let* ((root (%car ws)) (lang (%car (%cdr ws))) (files (lines-of (read-text (%car (%cdr (%cdr ws))))))
         (ofile (%car (%cdr (%cdr (%cdr ws))))) (table (tbl-new 64)))
    (begin (parser! lang root 1)
           (if (%eq? ofile "-") 0 (each (fn (l) (let ((t (%find l (tab) 0))) (tbl-put! table (%slice l 0 t) (%slice l (+ t 1) (%byte-len l))))) (lines-of (read-text ofile))))
           (let ((fails (keep (fn (x) x) (map (fn (f) (diff-one lang f table)) files))))
             (begin (say (list (itos (- (count files 0) (count fails 0))))) (each (fn (l) (say (list l))) fails) 0)))))
; #f when the file's tree agrees with the oracle's, else its failure line
(define (diff-one lang f table)
  (let* ((read (%sys-read f)) (src (if (%null? read) "" read))
         (ours (if (tree! 1 src f 2) (%sys-show (normal lang (%sys-value 2))) #f)) (ours-err (if ours #f (%sys-value 2)))
         (theirs (oracle-tree lang src f table)))
    (if (if ours (if (%eq? (%car theirs) (quote ok)) (%eq? ours (%cdr theirs)) #f) (if (not ours) (not (%eq? (%car theirs) (quote ok))) #f)) #f
        (cat (list f (tab) (if ours (around ours (if (%eq? (%car theirs) (quote ok)) (%cdr theirs) "")) (%symcat "error: " (flat ours-err)))
                   (tab) (if (%eq? (%car theirs) (quote ok)) (around (%cdr theirs) (if ours ours "")) (%symcat "error: " (flat (%cdr theirs)))))))))
; (ok . TEXT) or (no . WHY)
(define (oracle-tree lang src f table)
  (if (%eq? lang (quote qc)) (%cons (quote ok) (%sys-show (%sys-parse src)))
      (let ((t (first-hit (suffixes f) table)))
        (if (not t) (%cons (quote no) (%symcat f ": not in the oracle")) (if (%eq? t "!error") (%cons (quote no) "rejected") (%cons (quote ok) (%sys-show (%car (%sys-parse (cat (list "(quote " t ")")))))))))))
(define (first-hit keys table) (if (%null? keys) #f (let ((t (tbl-get table (%car keys) #f))) (if t t (first-hit (%cdr keys) table)))))
(define (flat s) (%slice (cat (map (fn (b) (text (list (if (= b 10) 32 (if (= b 9) 32 b))))) (bytes (%slice s 0 200)))) 0 200))
; the text of a around where it first differs from b
(define (around a b) (let ((at (first-diff a b 0))) (flat (%slice a (if (< at 60) 0 (- at 60)) (+ at 80)))))
(define (first-diff a b i) (if (if (< i (%byte-len a)) (< i (%byte-len b)) #f) (if (= (%symbyte a i) (%symbyte b i)) (first-diff a b (+ i 1)) i) i))
; a tree with what differs by design blanked (JS): a tagged template's site, an assignment target's parenthesized flag
(define (normal lang v) (if (%eq? lang (quote js)) (blank-sites v) v))
(define (blank-sites v)
  (if (if (%null? v) #t (not (%eq? (%kind v) (quote list)))) v
      (let ((items (map blank-sites v)) (tag (%sys-show (%car v))))
        (cond ((if (%eq? tag "(str 84 97 103 84 109 112 108)") (= (count items 0) 4) #f) (set-nth items 3 0))
              ((if (%eq? tag "(str 73 100 101 110 116)") (= (count items 0) 3) #f) (set-nth items 2 0))
              (else items)))))
(define (set-nth xs i x) (if (= i 0) (%cons x (%cdr xs)) (%cons (%car xs) (set-nth (%cdr xs) (- i 1) x))))
(define (dispatch ws)
  (if (%null? ws) (fail "usage: qx check|build|qc|job|kernel|kq-run|kq-surf|kq-clif|kq-forms|kq-image|kq-native|parse|parse-diff|jstree|kq-js|kq-lua|kq-p1|prof ...")
      (let ((c (%car ws)) (r (%cdr ws)))
        (case c
          ((check) (cmd-check r)) ((build) (cmd-build r)) ((qc) (cmd-qc r)) ((job) (cmd-job r))
          ((kernel kq-run) (cmd-kernel r)) ((kq-surf) (cmd-surf r)) ((kq-clif) (cmd-clif r)) ((kq-forms) (cmd-forms r)) ((kq-image) (cmd-image r)) ((kq-native) (cmd-native r))
          ((parse) (cmd-parse r)) ((parse-diff) (cmd-parse-diff r)) ((jstree) (cmd-jstree r)) ((kq-js) (cmd-js r))
          ((parse-diff-part) (cmd-parse-diff-part r)) ((kq-lua) (cmd-lua r)) ((kq-p1) (cmd-p1 r)) ((prof) (cmd-prof r))
          (else (fail (cat (list "unknown subcommand " c))))))))

; qx holds itself to the rules it holds every program to (checked once per change, like any program)
(define (DRIVER) (in-roots (quote ("qc/kernel/lib/table.qc" "qc/qx/main.qc"))))
(begin (load! (DRIVER) (quote ()) 13) (check-slow! (DRIVER)) (dispatch (WORDS)) 0)
