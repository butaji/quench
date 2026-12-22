; qx: the developer's command line, one QC program on the kernel. The seed (src/bin/qx/main.rs) expands
; this file with surface.qc and runs it with (%sys-args) = (EXE ROOT COMMAND ARG...). Every command is a
; row of COMMANDS; a program qx runs is data handed to %sys-eval, which runs it in a heap of its own and
; keeps its value in a slot, so a large term (an expansion) stays out of this heap between runs.
;
;   qx build [OUT]               quench: the seed with each language's machine-code image (default target/quench)
;   qx check [WORD...]           every check (qc/qx/check/): WORDs pick corpora, or test262 / mix-laws
;   qx run FILE [ARGS...]        a .lua or .js file as quench runs it; .qc files (or a folder) on bytecode
;   qx prof [-n N] FILE [ARGS...] FILE's bytecode run with the instructions of each QC function counted
;   qx show STEP FILE [ARGS...]  a middle step: tree, qc (kernel forms), free, residual, forms, value, image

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
         (file (cat (list (EXPANDED) "/" name "." key ".qc"))))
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
(define (js-term tree path)
  (begin (parser! (quote js-front) (ROOT) 3)
         (expand-once! "js-run-path" (spec-files (JS-FILES)) (quote ((fn (js-tree js-path) (js-run-p js-parser-fn js-tree js-path)))) 4)
         (js-front (list (kept 4) (quoted tree) (quoted path)))))
; the mix of term with nothing static, into slot
(define (mix! term slot)
  (begin (expand! (in-roots (quote ("qc/kernel/words.qc" "qc/kernel/spec.qc" "qc/kernel/clean.qc" "qc/kernel/rules.qc" "qc/kernel/facts.qc" "qc/kernel/bta.qc"))) (list (quote mix)) 6)
         (let ((r (value-of (quote bc) (list (quote let) (list (list (quote mix) (kept 6))) (list (quote mix) (quoted term) (quote (quote ())))) slot)))
           (if (if (%eq? (%kind r) (quote list)) (%eq? (%car r) (quote mix-error)) #f) (%symcat "error: " (%sys-text (%cdr r))) #f))))
(define (with-argv args term) (list (quote let) (list (list (quote argv) (quoted args))) term))

; the machine-code image of qc/qx/LANG-main.qc (the runtime and parser, reading the program at run time),
; kept in the tree's target/qx-image/ by the hash of its sources and of qx, so it follows edits of the QC it
; is made of; the first job to need it makes it under a lock
(define (IMAGES) (in-root "target/qx-image"))
(define (image-sources lang)
  (append (in-roots (list "qc/kernel/surface.qc" "qc/kernel/slow.qc" "qc/kernel/lib/table.qc" (cat (list "qc/qx/" lang "-main.qc"))))
          (append (map (fn (f) (in-root f)) (%car (lang-row (if (%eq? lang "js") (quote js-front) lang))))
                  (spec-files (if (%eq? lang "js") (JS-FILES) (LUA-FILES))))))
(define (main-term lang) (let ((f (list (in-root (cat (list "qc/qx/" lang "-main.qc")))))) (if (%eq? lang "js") (js-term! f (quote ())) (lua-term! f (quote ())))))
(define (main-image lang)
  (let* ((key (itos (%rem (+ (* 31 (hashes (image-sources lang) 7)) (%sys-mtime (EXE))) 140737488355327)))
         (img (cat (list (IMAGES) "/" lang "-main." key ".img"))) (fresh (fn () (< 0 (%sys-mtime img)))))
    (if (fresh) img
        (begin (%sys-run (list (list "mkdir" "-p" (IMAGES))) 10000)
               (%sys-lock (cat (list (IMAGES) "/" lang ".lock")))
               (if (fresh) img
                   (let ((tmp (cat (list img ".tmp"))))
                     (begin (run! (quote image) (list tmp (main-term lang)) 7)
                            (if (%sys-rename tmp img) (begin (drop-stale lang (cat (list lang "-main." key ".img"))) img) (fail (%symcat "cannot write " img))))))))))
; removes the images of lang other than the file named keep
(define (drop-stale lang keep)
  (each (fn (n) (if (if (starts? (cat (list lang "-main.")) n) (if (%eq? n keep) #f #t) #f) (%sys-remove (cat (list (IMAGES) "/" n))) #f)) (%sys-list (IMAGES))))
; ---- the commands: build, check, run, prof, show
(define (one ws usage) (if (if (%null? ws) #f (%null? (%cdr ws))) (%car ws) (fail (%symcat "usage: qx " usage))))
; a QC program's value, run on bytecode with ARGS as %sys-args after EXE: its files are a directory's .qc
; files, or the .qc files given
(define (qc-value files args) (begin (checked-expand! files (quote ()) 0) (%sys-set-args (%cons (EXE) args)) (value-of (quote bc) (kept 0) 1)))
(define (cmd-qc ws) (if (%null? ws) (fail "no program") (let ((v (qc-value (program-files (%car ws)) (%cdr ws)))) (if (%eq? v 0) 0 (fail (%sys-text v))))))
(define (in-root-qc file ws) (begin (if (%sys-cd (ROOT)) 0 (fail "cannot enter the tree")) (cmd-qc (%cons file ws))))
(define (cmd-check ws) (in-root-qc "qc/qx/check/" ws))
; the language of a file, by its extension
(define (lang-of f) (cond ((ends? ".lua" f) (quote lua)) ((ends? ".js" f) (quote js)) ((ends? ".qc" f) (quote qc)) (else (fail (cat (list f ": not a .qc, .lua or .js file"))))))
(define (error-value? v) (if (%eq? (%kind v) (quote list)) (if (%null? v) #f (%eq? (%car v) (quote error))) #f))
(define (say-value v) (if (error-value? v) (fail (%sys-text (%cdr v))) (out (%sys-text v))))
; qx run FILE [ARGS...]: a Lua or JS file as quench runs it (its language's machine-code image); a QC
; file, or a folder of them, on bytecode, its value printed as data
(define (cmd-run ws)
  (if (%null? ws) (fail "usage: qx run FILE [ARGS...]")
      (let ((f (%car ws)))
        (if (if (%null? (%sys-list f)) (%eq? (lang-of f) (quote qc)) #t)
            (let ((v (qc-value (program-files f) (%cdr ws)))) (if (error-value? v) (fail (%sys-text (%cdr v))) (out (%sys-show v))))
            (say-value (value-of (quote native) (%cons (main-image (%sys-text (lang-of f))) ws) 0))))))
; qx build [OUT]: quench (default target/quench), the seed beside qx with each language's image
(define (LANGS) (quote ("lua")))
(define (cmd-build ws)
  (let ((t0 (%sys-clock)) (o (if (%null? ws) (in-root "target/quench") (%car ws))))
    (begin (let ((r (%sys-pack o (cat (list (dir-of (EXE)) "quench")) (map (fn (l) (list l (main-image l))) (LANGS))))) (if (%eq? r 0) 0 (fail (%sys-text r))))
           (err (list "built " o " in " (itos (- (%sys-clock) t0)) " ms")))))
(define (dir-of p) (let cut ((i (- (%byte-len p) 1))) (if (< i 0) "" (if (= (%symbyte p i) 47) (%slice p 0 (+ i 1)) (cut (- i 1))))))
; qx show STEP FILE [ARGS...]: a middle step of a file. tree: its syntax tree. qc: its kernel forms (a .qc
; file expanded; a Lua or JS file as the term its runtime runs). free: a Lua chunk's term with argv free.
; residual: P1 of that term. forms: the kernel forms' lowered forms. value: its value on bytecode (a Lua or
; JS file's output; phases and allocated words on stderr); `-e TEXT` before FILE puts Lua TEXT before the
; chunk on its first line. image: the path of its language's machine-code image, made if stale.
(define (cmd-show ws)
  (if (if (%null? ws) #t (%null? (%cdr ws))) (fail "usage: qx show tree|qc|free|residual|forms|value|image FILE [ARGS...]")
      (let* ((step (%car ws)) (pre (if (%eq? (%car (%cdr ws)) "-e") (%car (%cdr (%cdr ws))) #f)) (r (if pre (%cdr (%cdr (%cdr ws))) (%cdr ws))))
        (show-step step pre (%car r) (map (fn (a) (%car (%sys-parse a))) (%cdr r))))))
(define (file-term! lang pre file args)
  (case lang
    ((qc) (checked-expand! (list file) (quote ()) 4))
    ((lua) (lua-run-term (if pre (file-tree-pre! (quote lua) file pre 2) (file-tree! (quote lua) file 2)) (if (%null? args) (LUA-ARGS) args)))
    (else (js-term (file-tree! (quote js) file 2) file))))
(define (show-data v) (say (list (%sys-show v))))
(define (show-step step pre file args)
  (let ((lang (lang-of file)))
    (case step
      ((tree) (show-data (value-of (quote bc) (quoted (file-tree! lang file 2)) 3)))
      ((qc) (show-data (value-of (quote bc) (quoted (file-term! lang pre file args)) 7)))
      ((free) (begin (file-tree! (quote lua) file 2) (show-data (value-of (quote bc) (quoted (lua-free (kept 2))) 7))))
      ((residual) (begin (file-tree! (quote lua) file 2) (let ((e (mix! (lua-free (kept 2)) 7))) (if e (fail e) (show-data (value-of (quote bc) (quoted (kept 7)) 7))))))
      ((forms) (say (list (%sys-text (value-of (quote forms) (file-term! lang pre file args) 0)))))
      ((value) (show-value lang pre file args))
      ((image) (say (list (main-image (%sys-text lang)))))
      (else (fail (cat (list "no step " step)))))))
(define (show-value lang pre file args)
  (let* ((t0 (%sys-clock)) (term (file-term! lang pre file args)) (t1 (%sys-clock)) (ok (%sys-eval (quote bc) term 5)) (t2 (%sys-clock)) (v (%sys-value 5)))
    (begin (err (list "term " (itos (- t1 t0)) " ms run " (itos (- t2 t1)) " ms alloc " (itos (%sys-allocated)) " words"))
           (if (not ok) (fail v) (if (%eq? lang (quote qc)) (if (error-value? v) (fail (%sys-text (%cdr v))) (out (%sys-show v))) (say-value v))))))
; prof: FILE's bytecode run (show value) with every kernel run counted; the top functions by instructions, on stderr
; -n N first: each run stops after N instructions (a run that does not end)
(define (cmd-prof given)
  (let* ((n? (if (%null? given) #f (%eq? (%car given) "-n"))) (ws (if n? (%cdr (%cdr given)) given)))
    (begin (%sys-count #t (if n? (%car (%sys-parse (%car (%cdr given)))) #f)) (cmd-show (%cons "value" ws)) (%sys-count #f 11) (prof-report))))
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

(define (dispatch ws)
  (if (%null? ws) (fail "usage: qx build|check|run|prof|show ...")
      (let ((c (%car ws)) (r (%cdr ws)))
        (case c
          ((build) (cmd-build r)) ((check) (cmd-check r)) ((run) (cmd-run r)) ((prof) (cmd-prof r)) ((show) (cmd-show r))
          (else (fail (cat (list "unknown command " c ": qx build|check|run|prof|show"))))))))

; qx holds itself to the rules it holds every program to (checked once per change, like any program)
(define (DRIVER) (in-roots (quote ("qc/kernel/lib/table.qc" "qc/qx/main.qc"))))
(begin (load! (DRIVER) (quote ()) 13) (check-slow! (DRIVER)) (dispatch (WORDS)) 0)
