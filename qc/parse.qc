; parse.qc: the parser core a grammar is written over: a cursor on the source that scans one token
; at a time (on demand, as Lua's lexer does, so a lexical error is raised when the parser reaches
; it), the errors in Lua's format (`chunk:line: msg near 'token'`), and the tree's nodes. A node is
; a Block {tag, line, kid...}. The lexer is Lua 5.4's lexical grammar; a grammar reads its tokens
; with `ps-test?`, `ps-expect!` and `ps-check-match!` and builds its nodes with `ps-node`.

; The lexer's state: the source, its length and chunk name, the next byte (1-based), the line.
(define LX-SRC "")
(define LX-N 0)
(define LX-CHUNK "")
(define LX-POS 1)
(define LX-LINE 1)
; The current token: its kind (a keyword or symbol's text, or <name> <string> <int> <float> <eof>
; <char>), its payload (a name's, string's or numeral's value), its line where it ends, its span.
(define TK "<eof>")
(define TV nil)
(define TLINE 1)
(define TSTART 1)
(define TEND 1)
; A short string's decoded bytes, while it is scanned.
(define LX-BUF "")

; The tables a scan looks words up in: a table of the words that are keys (their value true), and
; a table from each key to its value (`pairs` is key, value, key, value...).
(define (word-set words)
  (let ((t (table)) (i 1))
    (while (<= i (len words))
      (put! t (get words i) #t)
      (set! i (+ i 1)))
    t))
(define (pairs-table pairs)
  (let ((t (table)) (i 1))
    (while (<= i (len pairs))
      (put! t (get pairs i) (get pairs (+ i 1)))
      (set! i (+ i 2)))
    t))
; Each symbol keyed by its bytes: one byte, or two (the first times 256, plus the second).
(define (symbols-by-byte syms)
  (let ((t (table)) (i 1))
    (while (<= i (len syms))
      (put! t (str-byte (get syms i) 1) (get syms i))
      (set! i (+ i 1)))
    t))
(define (symbols-by-pair syms)
  (let ((t (table)) (i 1))
    (while (<= i (len syms))
      (let ((s (get syms i)))
        (put! t (+ (* (str-byte s 1) 256) (str-byte s 2)) s))
      (set! i (+ i 1)))
    t))

(define KEYWORDS (word-set (list "and" "break" "do" "else" "elseif" "end" "false" "for" "function" "goto" "if" "in" "local" "nil" "not" "or" "repeat" "return" "then" "true" "until" "while")))
(define SYMBOL1 (symbols-by-byte (list "+" "-" "*" "/" "%" "^" "#" "&" "~" "|" "<" ">" "=" "(" ")" "{" "}" "[" "]" ";" ":" "," ".")))
(define SYMBOL2 (symbols-by-pair (list "//" "==" "~=" "<=" ">=" "<<" ">>" "::" "..")))
; The byte sets the scans run over: a name's bytes, the blanks, and the bytes that end a run of text.
(define NAME-BYTES "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_")
(define BLANKS (.. " " (str-char 9) (str-char 11) (str-char 12)))
(define NEWLINES (.. (str-char 10) (str-char 13)))
(define STRING-STOPS (.. NEWLINES (str-char 92) (str-char 34) (str-char 39)))
(define LONG-STOPS (.. NEWLINES "]"))

; ---- bytes ----

; The byte at p (1-based), 0 past either end.
(define (lx-at p) (if (and (>= p 1) (<= p LX-N)) (str-byte LX-SRC p) 0))
; The bytes a..b (1-based, inclusive) of the source.
(define (lx-text a b) (str-sub LX-SRC a b))
(define (lx-alpha? c) (or (and (>= c 97) (<= c 122)) (and (>= c 65) (<= c 90)) (= c 95)))
(define (lx-digit? c) (and (>= c 48) (<= c 57)))
(define (lx-xdigit? c) (or (lx-digit? c) (and (>= c 97) (<= c 102)) (and (>= c 65) (<= c 70))))
(define (lx-hex-value c) (if (lx-digit? c) (- c 48) (- (if (>= c 97) c (+ c 32)) 87)))
(define (lx-newline? c) (or (= c 10) (= c 13)))
(define (lx-space? c) (or (= c 32) (= c 9) (= c 11) (= c 12)))
(define (lx-add! b) (set! LX-BUF (.. LX-BUF (str-char b))))

; ---- errors ----

; Raises `msg` at the current line, quoting `near` (already quoted, or <eof>).
(define (lx-raise msg near)
  (fail (.. LX-CHUNK ":" (to-str LX-LINE) ": " msg " near " near)))

; An error in the token being scanned, quoting its source so far (Lua's error_here).
(define (lx-error msg) (lx-raise msg (.. "'" (lx-text TSTART (- LX-POS 1)) "'")))

(define (lx-eof-error msg) (lx-raise msg "<eof>"))

; A failed string escape: quotes the delimiter, the decoded bytes and the raw bytes esc..last.
(define (lx-string-error esc last msg)
  (lx-raise msg (.. "'" (lx-text TSTART TSTART) LX-BUF (lx-text esc last) "'")))

; `ok`, or a string error at the escape esc, quoting through the byte at LX-POS.
(define (lx-check ok esc msg)
  (if ok #f (lx-string-error esc (if (< LX-POS LX-N) LX-POS LX-N) msg)))

; The current token, as the parser's errors quote it.
(define (ps-near)
  (cond ((= TK "<eof>") "<eof>")
        ((= (str-byte TK 1) 60)
         (if (= TK "<char>")
             (let ((b (str-byte LX-SRC TSTART)))
               (if (< b 32) (.. "'<" (str-char 92) (to-str b) ">'") (.. "'" (lx-text TSTART (- TEND 1)) "'")))
             (.. "'" (lx-text TSTART (- TEND 1)) "'")))
        (else (.. "'" TK "'"))))

; `msg` at the current token's line, quoting the token.
(define (ps-error msg) (fail (.. LX-CHUNK ":" (to-str TLINE) ": " msg " near " (ps-near))))

; `msg` at the current token's line, quoting nothing.
(define (ps-error-line msg) (fail (.. LX-CHUNK ":" (to-str TLINE) ": " msg)))

; A token as "X expected" reads it: keywords and symbols quoted, the others by their class.
(define (ps-token-name t)
  (cond ((= (str-byte t 1) 60)
         (cond ((= t "<eof>") "<eof>") ((= t "<string>") "<string>") ((= t "<int>") "<integer>")
               ((= t "<float>") "<number>") (else "<name>")))
        (else (.. "'" t "'"))))

; ---- the scanner ----

; Sets the current token.
(define (lx-set! kind v)
  (set! TK kind)
  (set! TV v))

; Steps over one blank, line break or comment; false at the next token.
(define (lx-skip-one)
  (if (> LX-POS LX-N)
      #f
      (let ((c (str-byte LX-SRC LX-POS)))
        (cond ((lx-newline? c) (lx-newline!) #t)
              ((lx-space? c) (set! LX-POS (str-span LX-SRC LX-POS BLANKS)) #t)
              ((and (= c 45) (= (lx-at (+ LX-POS 1)) 45)) (lx-comment!) #t)
              (else #f)))))

; Steps over a line break: \n, \r, \r\n or \n\r count once.
(define (lx-newline!)
  (let ((c (lx-at LX-POS)))
    (set! LX-POS (+ LX-POS 1))
    (let ((d (lx-at LX-POS)))
      (if (and (lx-newline? d) (not (= d c))) (set! LX-POS (+ LX-POS 1)) #f)
      (set! LX-LINE (+ LX-LINE 1)))))

; Scans the next token into the current token.
(define (lx-scan!)
  (while (lx-skip-one) #f)
  (set! TSTART LX-POS)
  (if (> LX-POS LX-N)
      (lx-set! "<eof>" nil)
      (lx-token! (str-byte LX-SRC LX-POS)))
  (set! TLINE LX-LINE)
  (set! TEND LX-POS))

(define (lx-token! c)
  (cond ((lx-alpha? c) (lx-name!))
        ((or (lx-digit? c) (and (= c 46) (lx-digit? (lx-at (+ LX-POS 1))))) (lx-number!))
        ((or (= c 34) (= c 39)) (lx-string! c))
        ((= c 91) (lx-bracket!))
        ((and (= c 46) (= (lx-at (+ LX-POS 1)) 46) (= (lx-at (+ LX-POS 2)) 46))
         (set! LX-POS (+ LX-POS 3))
         (lx-set! "..." nil))
        (else (lx-symbol! c))))

; A symbol: the two-byte one that starts here, else the one-byte one, else a stray byte.
(define (lx-symbol! c)
  (let ((two (get SYMBOL2 (+ (* c 256) (lx-at (+ LX-POS 1))))))
    (if two
        (do (set! LX-POS (+ LX-POS 2)) (lx-set! two nil))
        (let ((one (get SYMBOL1 c)))
          (set! LX-POS (+ LX-POS 1))
          (if one (lx-set! one nil) (lx-set! "<char>" nil))))))

(define (lx-name!)
  (let ((p (str-span LX-SRC (+ LX-POS 1) NAME-BYTES)))
    (let ((s (lx-text LX-POS (- p 1))))
      (set! LX-POS p)
      (if (get KEYWORDS s)
          (lx-set! s nil)
          (lx-set! "<name>" s)))))

; The end of a numeral that starts at p: every byte it may hold, exponents with their sign.
(define (lx-numeral-end p hex)
  (let ((q p) (go #t))
    (while go
      (let ((c (lx-at q)))
        (cond ((if hex (or (= c 112) (= c 80)) (or (= c 101) (= c 69)))
               (set! q (+ q (if (or (= (lx-at (+ q 1)) 43) (= (lx-at (+ q 1)) 45)) 2 1))))
              ((or (lx-xdigit? c) (= c 46)) (set! q (+ q 1)))
              (else (set! go #f)))))
    q))

; A numeral, converted whole (Lua's read_numeral): `3x` or `1..2` is one malformed numeral.
(define (lx-number!)
  (let ((hex (and (= (lx-at LX-POS) 48) (or (= (lx-at (+ LX-POS 1)) 120) (= (lx-at (+ LX-POS 1)) 88)))))
    (let ((p (lx-numeral-end (if hex (+ LX-POS 2) LX-POS) hex)))
      (if (lx-alpha? (lx-at p)) (set! p (+ p 1)) #f)
      (set! LX-POS p)
      (let ((v (to-number (lx-text TSTART (- p 1)))))
        (if (not v) (lx-error "malformed number") #f)
        (lx-set! (if (integer? v) "<int>" "<float>") v)))))

; ---- long brackets and comments ----

; At `[`: the level of a long bracket `[==[` that opens here, moving past it; -1 when none opens.
(define (lx-long-open!)
  (let ((p (+ LX-POS 1)))
    (while (= (lx-at p) 61) (set! p (+ p 1)))
    (if (= (lx-at p) 91)
        (let ((level (- (- p LX-POS) 1)))
          (set! LX-POS (+ p 1))
          level)
        -1)))

; At `]`: whether `]==]` of `level` closes here, moving past it.
(define (lx-all-eq? a b c)
  (cond ((> a b) #t)
        ((= (lx-at a) c) (lx-all-eq? (+ a 1) b c))
        (else #f)))
(define (lx-long-closes? level)
  (let ((close (+ (+ LX-POS 1) level)))
    (if (and (= (lx-at close) 93) (lx-all-eq? (+ LX-POS 1) (- close 1) 61))
        (do (set! LX-POS (+ close 1)) #t)
        #f)))

; After a long bracket's opening: the body up to its close. A first line break is dropped and every
; line break reads as \n; `keep` collects the body into LX-BUF.
(define (lx-long-body! level keep)
  (let ((first-line LX-LINE) (go #t))
    (set! LX-BUF "")
    (if (lx-newline? (lx-at LX-POS)) (lx-newline!) #f)
    (while go
      (let ((q (str-cspan LX-SRC LX-POS LONG-STOPS)))
        (if keep (set! LX-BUF (.. LX-BUF (lx-text LX-POS (- q 1)))) #f)
        (set! LX-POS q)
        (cond ((> q LX-N)
               (lx-eof-error (.. "unfinished long " (if keep "string" "comment") " (starting at line " (to-str first-line) ")")))
              ((= (lx-at q) 93)
               (if (lx-long-closes? level)
                   (set! go #f)
                   (do (set! LX-POS (+ LX-POS 1)) (if keep (set! LX-BUF (.. LX-BUF "]")) #f))))
              (else (lx-newline!) (if keep (set! LX-BUF (.. LX-BUF (str-char 10))) #f)))))))

; At `--`: a long comment, or one to the end of the line.
(define (lx-comment!)
  (set! LX-POS (+ LX-POS 2))
  (let ((level (if (= (lx-at LX-POS) 91) (lx-long-open!) -1)))
    (if (>= level 0)
        (lx-long-body! level #f)
        (set! LX-POS (str-cspan LX-SRC LX-POS NEWLINES)))))

; At `[`: a long string, `[` itself, or an error for `[=` with no second `[`.
(define (lx-bracket!)
  (let ((level (lx-long-open!)))
    (cond ((>= level 0)
           (lx-long-body! level #t)
           (lx-set! "<string>" LX-BUF))
          ((= (lx-at (+ LX-POS 1)) 61)
           (let ((p (+ LX-POS 1)))
             (while (= (lx-at p) 61) (set! p (+ p 1)))
             (set! LX-POS p)
             (lx-error "invalid long string delimiter")))
          (else
           (set! LX-POS (+ LX-POS 1))
           (lx-set! "[" nil)))))

; ---- short strings ----

(define (lx-string! delim)
  (set! LX-BUF "")
  (set! LX-POS (+ LX-POS 1))
  (let ((go #t))
    (while go
      (let ((q (str-cspan LX-SRC LX-POS STRING-STOPS)))
        (set! LX-BUF (.. LX-BUF (lx-text LX-POS (- q 1))))
        (set! LX-POS q)
        (let ((c (lx-at q)))
          (cond ((> q LX-N) (lx-eof-error "unfinished string"))
                ((= c 92) (lx-escape! q))
                ((= c delim) (set! LX-POS (+ LX-POS 1)) (set! go #f))
                ((or (= c 34) (= c 39)) (set! LX-POS (+ LX-POS 1)) (lx-add! c))
                (else (lx-string-error LX-POS (- LX-POS 1) "unfinished string"))))))
    (lx-set! "<string>" LX-BUF)))

; At the backslash esc: decodes one escape into LX-BUF.
(define (lx-escape! esc)
  (set! LX-POS (+ LX-POS 1))
  (let ((c (lx-at LX-POS)))
    (let ((b (lx-simple-escape c)))
    (cond ((>= b 0) (set! LX-POS (+ LX-POS 1)) (lx-add! b))
          ((lx-newline? c) (lx-newline!) (lx-add! 10))
          ((= c 120) (lx-hex-escape! esc))
          ((= c 122) (lx-skip-space!))
          ((= c 117) (lx-utf8-escape! esc))
          ((> LX-POS LX-N) #f)
          (else (lx-check (lx-digit? c) esc "invalid escape sequence")
                (lx-decimal-escape! esc))))))

(define (lx-simple-escape c)
  (cond ((= c 97) 7) ((= c 98) 8) ((= c 102) 12) ((= c 110) 10) ((= c 114) 13) ((= c 116) 9)
        ((= c 118) 11) ((or (= c 92) (= c 34) (= c 39)) c) (else -1)))

(define (lx-hex-escape! esc)
  (set! LX-POS (+ LX-POS 1))
  (lx-check (lx-xdigit? (lx-at LX-POS)) esc "hexadecimal digit expected")
  (let ((hi (lx-hex-value (lx-at LX-POS))))
    (set! LX-POS (+ LX-POS 1))
    (lx-check (lx-xdigit? (lx-at LX-POS)) esc "hexadecimal digit expected")
    (let ((lo (lx-hex-value (lx-at LX-POS))))
      (set! LX-POS (+ LX-POS 1))
      (lx-add! (+ (* hi 16) lo)))))

(define (lx-decimal-escape! esc)
  (let ((r 0) (i 0))
    (while (and (< i 3) (lx-digit? (lx-at LX-POS)))
      (set! r (+ (* r 10) (- (lx-at LX-POS) 48)))
      (set! LX-POS (+ LX-POS 1))
      (set! i (+ i 1)))
    (lx-check (<= r 255) esc "decimal escape too large")
    (lx-add! r)))

; `\z`: skips the white space that follows, line breaks included.
(define (lx-skip-space!)
  (set! LX-POS (+ LX-POS 1))
  (let ((go #t))
    (while go
      (let ((c (lx-at LX-POS)))
        (cond ((lx-newline? c) (lx-newline!))
              ((lx-space? c) (set! LX-POS (+ LX-POS 1)))
              (else (set! go #f)))))))

; `\u{XXX}`: the code point in Lua's extended UTF-8 (up to 6 bytes).
(define (lx-utf8-escape! esc)
  (set! LX-POS (+ LX-POS 1))
  (lx-check (= (lx-at LX-POS) 123) esc "missing '{'")
  (set! LX-POS (+ LX-POS 1))
  (lx-check (lx-xdigit? (lx-at LX-POS)) esc "hexadecimal digit expected")
  (let ((r (lx-hex-value (lx-at LX-POS))))
    (set! LX-POS (+ LX-POS 1))
    (while (lx-xdigit? (lx-at LX-POS))
      (lx-check (<= r 134217727) esc "UTF-8 value too large")
      (set! r (+ (* r 16) (lx-hex-value (lx-at LX-POS))))
      (set! LX-POS (+ LX-POS 1)))
    (lx-check (= (lx-at LX-POS) 125) esc "missing '}'")
    (set! LX-POS (+ LX-POS 1))
    (lx-add-utf8! r)))

; Lua's luaO_utf8esc: the continuation bytes last-first, then the lead byte with the length marker.
(define (lx-add-utf8! x)
  (if (< x 128)
      (lx-add! x)
      (let ((v x) (fm 63) (tails "") (go #t))
        (while go
          (set! tails (.. (str-char (+ 128 (& v 63))) tails))
          (set! v (>> v 6))
          (set! fm (>> fm 1))
          (if (<= v fm) (set! go #f) #f))
        (set! LX-BUF (.. LX-BUF (str-char (& (+ (<< (~ fm) 1) v) 255)) tails)))))

; ---- the cursor ----

; The lexer's state, to resume from (a lookahead that does not stay).
(define (ps-mark) (list LX-POS LX-LINE TK TV TLINE TSTART TEND))
(define (ps-reset! m)
  (set! LX-POS (get m 1))
  (set! LX-LINE (get m 2))
  (set! TK (get m 3))
  (set! TV (get m 4))
  (set! TLINE (get m 5))
  (set! TSTART (get m 6))
  (set! TEND (get m 7)))

; Whether the token after the current one is `t`.
(define (ps-peek? t)
  (let ((m (ps-mark)))
    (lx-scan!)
    (let ((r (= TK t)))
      (ps-reset! m)
      r)))

; Whether the current token is `t`; when it is, steps past it.
(define (ps-test? t)
  (if (= TK t) (do (lx-scan!) #t) #f))

; Steps past the current token, which must be `t`.
(define (ps-expect! t)
  (if (= TK t) (lx-scan!) (ps-error (.. (ps-token-name t) " expected"))))

; Closes a construct `who` opened at `line`: names the opener when it is on another line.
(define (ps-check-match! what who line)
  (cond ((= TK what) (lx-scan!))
        ((= line TLINE) (ps-expect! what))
        (else (ps-error (.. (ps-token-name what) " expected (to close " (ps-token-name who) " at line " (to-str line) ")")))))

; The current name token's text, stepping past it.
(define (ps-name!)
  (if (= TK "<name>")
      (let ((n TV)) (lx-scan!) n)
      (ps-error "<name> expected")))

; ---- nodes ----

; The node {tag, line, kid...} built in the Block store: `code` makes its head and line, and each
; kid is appended as `put!` past the end makes it (kids is a table of non-nil kids).
(define (ps-node tag line kids)
  (let ((n (code tag line)) (i 1))
    (while (<= i (len kids))
      (put! n (+ (len n) 1) (get kids i))
      (set! i (+ i 1)))
    n))

; A table of kids, built by appending.
(define (ps-add! xs x) (put! xs (+ (len xs) 1) x))
