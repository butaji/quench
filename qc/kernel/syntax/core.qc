; syntax/core.qc: the one grammar core every front end is written on (Lua, JS, QC), in surface QC. A language
; file is loaded after it and defines the rows where languages differ:
;   (lx-token! c)       scans the token that starts with byte c (POS at c) into TK/TV
;   (lx-skip-one)       steps over one blank, line break or comment; #f at the next token
; Everything else is shared: the source cursor, byte classes, line breaks, text and names, numerals,
; punctuator tries, the token cursor (mark, peek, test, expect), errors, and precedence climbing.
;
; The source is a text (a symbol: any bytes), read in place by %symbyte, which is -1 past its end. POS is 0-based. A token is its
; kind TK (a keyword's or punctuator's symbol, or <name> <string> <int> <float> <eof> ...), its value
; TV, its line TLINE and its span TSTART..TEND. A parse error leaves the parse: (error . MESSAGE).
(define SRC 0) (define N 0) (define POS 0) (define LINE 1) (define CHUNK (quote ?))
(define TK (quote <eof>)) (define TV ()) (define TLINE 1) (define TSTART 0) (define TEND 0)
(define PREV-END 0) (define PREV-LINE 1)
; ---- the source ----
(define (count xs n) (if (%null? xs) n (count (%cdr xs) (%add n 1))))
(define (src-open! src chunk)
  (set! N (%byte-len src)) (set! SRC src) (set! CHUNK chunk)
  (set! POS 0) (set! LINE 1) (set! TK (quote <eof>)) (set! TV ()) (set! TLINE 1) (set! TSTART 0) (set! TEND 0)
  (set! PREV-END 0) (set! PREV-LINE 1))
; the byte at p, -1 past the end
(define (at p) (%symbyte SRC p))
(define (cur) (at POS))
(define (next) (at (%add POS 1)))
(define (adv! n) (set! POS (%add POS n)))
(define (eof?) (%le N POS))
; ---- byte classes ----
(define (in? c a b) (if (%le a c) (%le c b) 0))
(define (digit? c) (in? c 48 57))
(define (alpha? c) (if (in? c 97 122) 1 (if (in? c 65 90) 1 (%eq c 95))))
(define (xdigit? c) (if (digit? c) 1 (if (in? c 97 102) 1 (in? c 65 70))))
(define (xvalue c) (if (digit? c) (%sub c 48) (%sub (if (%le 97 c) c (%add c 32)) 87)))
(define (newline? c) (if (%eq c 10) 1 (%eq c 13)))
(define (space? c) (if (%eq c 32) 1 (if (%eq c 9) 1 (if (%eq c 11) 1 (%eq c 12)))))
; the position of the first byte at or past p that p? rejects
(define (span p ok?) (if (ok? (at p)) (span (%add p 1) ok?) p))
; ---- line breaks: \n, \r, \r\n and \n\r count once ----
(define (newline!)
  (let ((c (cur)))
    (adv! 1)
    (let ((d (cur))) (if (if (newline? d) (not (%eq d c)) 0) (adv! 1) 0))
    (set! LINE (%add LINE 1))))
(define (not x) (if x 0 1))
; ---- text ----
; the bytes a..b-1, a list
(define (bytes a b) (bytes-into a (%sub b 1) (quote ())))
(define (bytes-into a i acc) (if (%lt i a) acc (bytes-into a (%sub i 1) (%cons (%symbyte SRC i) acc))))
(define (text a b) (let ((t (%bytes-new (%sub b a)))) (text-fill t a b 0)))
(define (text-fill t p b i) (if (%lt p b) (begin (%byte-set t i (%symbyte SRC p)) (text-fill t (%add p 1) b (%add i 1))) t))
(define (tk1 c) (%symbytes (%cons c (quote ()))))
(define (mem? x xs) (if (%null? xs) 0 (if (%eq? x (%car xs)) 1 (mem? x (%cdr xs)))))
(define (rev xs acc) (if (%null? xs) acc (rev (%cdr xs) (%cons (%car xs) acc))))
(define (list-of-text s) (list-of-text-at s 0))
(define (list-of-text-at s i) (let ((c (%symbyte s i))) (if (%lt c 0) (quote ()) (%cons c (list-of-text-at s (%add i 1))))))
; the decimal digits of an int
(define (int-text n) (if (%lt n 0) (%symcat (tk1 45) (int-text (%neg n))) (%symbytes (digits n (quote ())))))
(define (digits n acc) (let ((d (%cons (%add 48 (%rem n 10)) acc))) (if (%lt n 10) d (digits (%div n 10) d))))
; symbols joined
(define (cat xs) (if (%null? xs) (%symbytes (quote ())) (%symcat (%car xs) (cat (%cdr xs)))))
; a growable byte buffer: a block [count, bytes...] (a string's decoded bytes, joined once at its end)
(define BUF (quote ()))
(define (buf-reset!) (set! BUF (quote ())))
(define (buf-add! b) (set! BUF (%cons b BUF)))
(define (buf-bytes) (rev BUF (quote ())))
; ---- errors: the parse ends with (error . MESSAGE) ----
(define (fail msg) (shift k (%cons (quote error) msg)))
(define (parse-run thunk) (reset (thunk)))
; ---- numerals ----
; the int the digits a..b-1 spell in base (wrapping, as Lua's hex), and whether a decimal one overflowed
(define (int-of a b base) (int-of-at a b base 0))
(define (int-of-at p b base acc) (if (%lt p b) (int-of-at (%add p 1) b base (%add (%mul acc base) (xvalue (at p)))) acc))
(define MAXINT 9223372036854775807)
(define (dec-fits? a b) (dec-fits-at a b 0))
(define (dec-fits-at p b acc)
  (if (%lt p b)
      (let ((d (%sub (at p) 48)))
        (if (%lt (%div (%sub MAXINT d) 10) acc) 0 (dec-fits-at (%add p 1) b (%add (%mul acc 10) d))))
      1))
; the float a decimal numeral's text spells, () when malformed
(define (dec-float a b) (%sym2f (text a b)))
; 2^e as a float, e an int
(define (pow2 e) (if (%lt e 0) (%fdiv (pow2 (%add e 1)) 2.0) (if (%eq e 0) 1.0 (%fmul (pow2 (%sub e 1)) 2.0))))
; ---- punctuators: a 128-entry block of lists ((rest-bytes . kind) ...); a language lists them longest first ----
(define (punct-table texts) (punct-fill (%alloc 128) texts))
(define (punct-fill t xs)
  (if (%null? xs) t
      (let ((s (%car xs)) (bs (list-of-text (%car xs))))
        (begin (%store t (%car bs) (append-1 (%load t (%car bs)) (%cons (%cdr bs) s)))
               (punct-fill t (%cdr xs))))))
(define (append-1 xs x) (if (if (%eq? xs 0) 1 (%null? xs)) (%cons x (quote ())) (%cons (%car xs) (append-1 (%cdr xs) x))))
; the kind of the longest punctuator at POS, stepping past it; () when none
(define (punct! t)
  (let ((c (cur)))
    (if (if (%le 0 c) (%lt c 128) 0)
        (let ((cands (%load t c))) (if (%eq? cands 0) (quote ()) (punct-try cands)))
        (quote ()))))
(define (punct-try cs)
  (if (%null? cs) (quote ())
      (let ((rest (%car (%car cs))))
        (if (follows? rest (%add POS 1))
            (begin (adv! (%add 1 (count rest 0))) (%cdr (%car cs)))
            (punct-try (%cdr cs))))))
(define (follows? bs p) (if (%null? bs) 1 (if (%eq (at p) (%car bs)) (follows? (%cdr bs) (%add p 1)) 0)))
; ---- the token cursor ----
(define (set-token! kind v) (set! TK kind) (set! TV v))
(define (scan!)
  (set! PREV-END TEND) (set! PREV-LINE TLINE)
  (while (lx-skip-one) 0)
  (set! TSTART POS)
  (if (eof?) (set-token! (quote <eof>) (quote ())) (lx-token! (cur)))
  (set! TLINE LINE)
  (set! TEND POS))
(define (mark) (list POS LINE TK TV TLINE TSTART TEND PREV-END PREV-LINE))
(define (nth xs i) (if (%eq i 0) (%car xs) (nth (%cdr xs) (%sub i 1))))
; one walk down the mark's nine cells (nth would walk each prefix again)
(define (reset! m)
  (let* ((a (%cdr m)) (b (%cdr a)) (c (%cdr b)) (d (%cdr c)) (e (%cdr d)) (f (%cdr e)) (g (%cdr f)) (h (%cdr g)))
    (set! POS (%car m)) (set! LINE (%car a)) (set! TK (%car b)) (set! TV (%car c)) (set! TLINE (%car d))
    (set! TSTART (%car e)) (set! TEND (%car f)) (set! PREV-END (%car g)) (set! PREV-LINE (%car h))))
(define (is? t) (%eq? TK t))
; whether the token after the current one is t
(define (peek? t) (let ((m (mark))) (scan!) (let ((r (is? t))) (reset! m) r)))
; whether the current token is t; when it is, steps past it
(define (test? t) (if (is? t) (begin (scan!) 1) 0))
; ---- precedence climbing: (climb limit) over a language's (bin-left op) (bin-right op) (unary-of tk),
; (unary-prio) and (operand), building nodes with (unary-node op line e) and (binary-node op line l r);
; line is the int line of the node's first token ----
(define (climb limit)
  (let ((start TLINE))
    (let ((e (let ((u (unary-of TK)))
               (if (%null? u) (operand)
                   (begin (scan!) (unary-node u start (climb (unary-prio))))))))
      (climb-rest e limit start))))
(define (climb-rest e limit start)
  (let ((left (bin-left TK)))
    (if (if (%null? left) 1 (%le left limit)) e
        (let ((op TK))
          (scan!)
          (let ((r (climb (let ((rp (bin-right op))) (if (%null? rp) left rp)))))
            (climb-rest (binary-node op start e r) limit start))))))
