(define (bytes s) (-> ((or sym nil)) (seq int))
  (let ((t (text-or-empty s))) (codes-back t (- (%byte-len t) 1) (quote ()))))
(define (text bs) (%symbytes bs))
(define (nl) (text (quote (10))))
(define (cat xs) (-> ((seq (or sym int))) sym) (cat-back (pairs-on xs (quote ()))))
(define (cat-back xs) (-> ((seq sym)) sym)
  (if (%null? xs) "" (if (%null? (%cdr xs)) (%car xs) (cat (pairs-back xs (quote ()))))))
(define (pairs-on xs acc) (-> ((seq (or sym int)) (seq sym)) (seq sym))
  (if (%null? xs)
    acc
    (if (%null? (%cdr xs))
      (%cons (as-text (%car xs)) acc)
      (pairs-on (%cdr (%cdr xs)) (%cons (%symcat (as-text (%car xs)) (as-text (%car (%cdr xs)))) acc)))))
(define (pairs-back xs acc) (-> ((seq sym) (seq sym)) (seq sym))
  (if (%null? xs)
    acc
    (if (%null? (%cdr xs))
      (%cons (%car xs) acc)
      (pairs-back (%cdr (%cdr xs)) (%cons (%symcat (%car (%cdr xs)) (%car xs)) acc)))))
(define (as-text x) (if (sym? x) x (%sys-show x)))
(define (itos n) (-> (int) sym) (if (< n 0) (%symcat "-" (itos (- 0 n))) (text (digit-codes n (quote ())))))
(define (say xs) (-> ((seq (or sym int))) int) (%sys-out 1 (%symcat (cat xs) (nl))))
(define (one-in s) (kid (%sys-parse (text-or-empty s)) 0))
(define (die-as who msg) (begin (%sys-out 2 (cat (list who ": " msg (nl)))) (%exit 1)))
(define (die msg) (die-as "qx" msg))
(define (int-in d) (if (int? d) d (die "a number was expected in what was read")))
(define (has-text? needle hay)
  (if (%eq? (%byte-len needle) 0) #t (if (< -1 (%find (text-or-empty hay) needle 0)) #t #f)))
(define (manifest-rows path) (-> (str) (seq data))
  (let ((s (%sys-read path))) (if (%null? s) (die (%symcat path ": cannot read")) (all-kids (one-in s)))))
(define (files-in rows) (-> ((seq data)) (-> (sym) (seq sym))) (fn (g) (uniq (group-files rows g))))
(define (group-files rows g)
  (let ((own (keep (fn (r) (%eq? (kid r 0) g)) rows)))
    (if (%null? own)
      (die (cat (list "no file group " g)))
      (concat-map (fn (x) (let ((f (text-or-empty x))) (if (ends? ".qc" f) (list f) (group-files rows f))))
        (kids-from (%car own) 1)))))
(define (HEAP-ROOM) 805306368)
(define (driver-key-from root rows) (-> (str (seq data)) int)
  (fold
    (fn (f h)
      (%rem (+ (* h 31) (%hash (text-or-empty (%sys-read (cat (list root "/" (%sys-text f))))))) 140737488355327))
    7 (kids-from (kid rows 0) 1)))
(define (ROOMY) (list (quote room) (list (quote heap-budget!) (FIRST-ROOM))))
(define (FIRST-ROOM) 33554432)
(define (text-in d i) (%sys-text (kid d i)))
(define (leaves t) (-> (data) int) (if (%eq? (%kind t) (quote list)) (+ (leaves (%car t)) (leaves (%cdr t))) 1))
(define (wrote? file text) (if (%eq? 0 (%sys-write file text)) #t #f))
(define (hexs n)
  (let ((k (int-in n)))
    (if (< k 16) (text (list (hex-digit k))) (%symcat (hexs (/ k 16)) (text (list (hex-digit (%rem k 16))))))))
(define (hex-digit d) (if (< d 10) (+ 48 d) (+ 87 d)))
(define (keep-text! file text) (if (wrote? file text) 0 (die (%symcat "cannot write " file))))
(define (HELD-SH) (-> () sym)
  "held() { [ -s \"$3\" ] && s=$(wc -c < \"$3\" | tr -d ' ') || s=0; w=0; [ \"$s\" -gt 1000000 ] && w=1; [ \"$s\" -gt \
   5000000 ] && case \"$2\" in */by.img) w=2;; esac; d=${QX_PLACES:-/tmp/qx-places}; [ \"$w\" -gt 0 ] && mkdir -p \
   \"$d\" && [ -w \"$d\" ] || exec \"$@\"\nif command -v flock >/dev/null 2>&1; then h=0; exec 7> \"$d/line\"; flock \
   7; while :; do for i in 1 2 3 4; do if [ \"$h\" = 0 ]; then exec 8> \"$d/$i\"; flock -n 8 && h=1; else exec 9> \
   \"$d/$i\"; flock -n 9 && h=2; fi; [ \"$h\" = \"$w\" ] && exec 7>&- && exec \"$@\"; done; sleep 0.05; done; \
   fi\nwhile ! mkdir \"$d/line.lk\" 2>/dev/null; do sleep 0.02; done\nh=0; s1=\"\"; s2=\"\"; while :; do for i in 1 2 \
   3 4; do if [ -d \"$d/$i.lk\" ]; then p=$(cat \"$d/$i.lk/pid\" 2>/dev/null || true); [ -n \"$p\" ] && ! kill -0 \
   \"$p\" 2>/dev/null && rm -rf \"$d/$i.lk\"; fi; if mkdir \"$d/$i.lk\" 2>/dev/null; then echo $$ > \"$d/$i.lk/pid\"; \
   if [ \"$h\" = 0 ]; then s1=\"$d/$i.lk\"; h=1; else s2=\"$d/$i.lk\"; h=2; fi; fi; [ \"$h\" = \"$w\" ] && { rmdir \
   \"$d/line.lk\" 2>/dev/null || true; trap '[ -z \"$s1\" ] || rm -rf \"$s1\"; [ -z \"$s2\" ] || rm -rf \"$s2\"' EXIT \
   INT TERM; \"$@\"; exit $?; }; done; sleep 0.05; done; }\n")
(define (placed-run argv) (-> ((seq sym)) (seq sym))
  (app (list "sh" "-c" (%symcat (HELD-SH) "held \"$@\"") "held") argv))
(define (text-before mark s) (-> (str str) str) (let ((at (%find s mark 0))) (if (< at 0) s (%slice s 0 at))))
