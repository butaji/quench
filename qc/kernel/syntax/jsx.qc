(define (tsx? t) (%and (src-flag (tsrc t)) 8))
(define (jsx-tok s p) (-> (Source int) Token) (lx-skip s p 0 p))
(define (jsx-at s p) (-> (Source int) int) (tstart (jsx-tok s p)))
(data JsxAttrs (JsxAttrs (jsx-props (seq Prop)) (jsx-key (or nil Expr)) (jsx-end int)))
(define (jsx-expr cx t) (-> (int Token) (pair Expr Token))
  (let ((r (jsx-element (within cx) (tsrc t) (tstart t)))) (%cons (%car r) (jsx-tok (tsrc t) (%cdr r)))))
(define (jsx-element cx s p) (-> (int Source int) (pair Expr int))
  (let* ((a (jsx-at s (%add p 1))) (b (jsx-name-end s a)) (name (text-in s a b)))
    (if (%eq a b)
      (if (%eq (byte s a) 62)
        (jsx-made cx s (id-node (quote %Fragment)) "" (JsxAttrs (quote ()) (quote ()) (%add a 1)) #t)
        (unexpected))
      (match (jsx-attrs cx s (jsx-at s b) (quote ()) (quote ()))
        ((JsxAttrs props key at)
         (let ((open (%eq (byte s at) 62)))
           (jsx-made cx s (jsx-tag name (byte s a)) name (JsxAttrs props key (%add at (if open 1 2))) open)))))))
(define (jsx-made cx s tag name attrs open) (-> (int Source Expr sym JsxAttrs truth) (pair Expr int))
  (match attrs
    ((JsxAttrs props key at)
     (let* ((r (if open (jsx-children cx s name at (quote ())) (%cons (quote ()) at)))
            (kids (%car r))
            (many (if (pair? kids) (pair? (%cdr kids)) #f))
            (all
              (if (pair? kids)
                (%cons (jsx-prop (quote children) (if many (Array (rev kids) 0) (%car kids))) props)
                props)))
       (%cons
         (Call (id-node (if many (quote %jsxs) (quote %jsx)))
           (%cons tag (%cons (Object (rev all) 0) (if (%null? key) (quote ()) (list key)))) 0)
         (%cdr r))))))
(define (jsx-prop name v) (-> (sym Expr) Prop) (Prop (Text name) v 0 (str-of (quote init))))
(define (jsx-name-end s p) (-> (Source int) int)
  (let ((c (byte s p))) (if (if (%lt c 0) #t (not (jsx-name-byte? c))) p (jsx-name-end s (%add p 1)))))
(define (jsx-name-byte? c) (-> (int) truth)
  (if (id-part? c) #t (if (within? c 45 46) #t (if (%eq c 58) #t (%lt 127 c)))))
(define (jsx-tag name c) (-> (sym int) Expr)
  (let ((dot (%find name "." 0)))
    (cond
      ((%lt 0 dot) (jsx-dots (jsx-head (%slice name 0 dot)) name (%add dot 1)))
      ((if (within? c 97 122) 1 (if (%lt -1 (%find name "-" 0)) 1 (%lt -1 (%find name ":" 0)))) (Str (str-of name) 0))
      (else (jsx-head name)))))
(define (jsx-head name) (-> (sym) Expr) (if (%eq? name (quote this)) (This) (id-node name)))
(define (jsx-dots e name from) (-> (Expr sym int) Expr)
  (let* ((dot (%find name "." from))
         (end (if (%lt dot 0) (%byte-len name) dot))
         (of (Member e (Text (%slice name from end)) 0 0)))
    (if (%lt dot 0) of (jsx-dots of name (%add dot 1)))))
(define (jsx-attrs cx s p props key) (-> (int Source int (seq Prop) (or nil Expr)) JsxAttrs)
  (let ((c (byte s p)))
    (cond
      ((%eq c 62) (JsxAttrs props key p))
      ((%eq c 47) (if (%eq (byte s (%add p 1)) 62) (JsxAttrs props key p) (unexpected)))
      ((%eq c 123)
       (let* ((r (assign-expr cx (want (jsx-tok s (%add p 1)) (quote ...)))) (z (%cdr r)))
         (if (tk? z (quote }))
           (jsx-attrs cx s (jsx-at s (tend z)) (%cons (SpreadProp (%car r) 0) props) key)
           (unexpected))))
      (else
        (let* ((e (jsx-name-end s p))
               (name (text-in s p e))
               (r (if (%eq e p) (unexpected) (jsx-value cx s (jsx-at s e) e)))
               (q (jsx-at s (%cdr r))))
          (if (%eq? name (quote key))
            (jsx-attrs cx s q props (%car r))
            (jsx-attrs cx s q (%cons (jsx-prop name (%car r)) props) key)))))))
(define (jsx-value cx s p back) (-> (int Source int int) (pair Expr int))
  (if (%eq (byte s p) 61)
    (let* ((q (jsx-blank s (%add p 1))) (c (byte s q)))
      (cond
        ((%eq c 34) (jsx-string s q "\""))
        ((%eq c 39) (jsx-string s q "'"))
        ((%eq c 60) (jsx-element cx s q))
        ((%eq c 123) (jsx-braced (assign-expr cx (jsx-tok s (%add q 1)))))
        (else (unexpected))))
    (%cons (Bool 1) back)))
(define (jsx-braced r) (-> ((pair Expr Token)) (pair Expr int))
  (if (tk? (%cdr r) (quote })) (%cons (%car r) (tend (%cdr r))) (unexpected)))
(define (jsx-blank s p) (-> (Source int) int)
  (let ((c (byte s p))) (if (if (space? c) 1 (newline? c)) (jsx-blank s (%add p 1)) p)))
(define (jsx-string s p quoted) (-> (Source int sym) (pair Expr int))
  (let ((end (%find (src-text s) quoted (%add p 1))))
    (if (%lt end 0) (unexpected) (%cons (Str (str-of (jsx-decoded (text-in s (%add p 1) end))) 0) (%add end 1)))))
(define (jsx-children cx s name p kids) (-> (int Source sym int (seq Expr)) (pair (seq Expr) int))
  (let* ((q (jsx-text-end s p))
         (text (cat (jsx-lines (text-in s p q) 0 (quote ()))))
         (now (if (%eq? text "") kids (%cons (Str (str-of text) 0) kids))))
    (cond
      ((%eq (byte s q) 123)
       (let ((u (jsx-tok s (%add q 1))))
         (if (tk? u (quote }))
           (jsx-children cx s name (tend u) now)
           (let ((r (jsx-braced (expr cx u)))) (jsx-children cx s name (%cdr r) (%cons (%car r) now))))))
      ((not (%eq (byte s q) 60)) (unexpected))
      ((%eq (byte s (%add q 1)) 47)
       (let* ((a (jsx-blank s (%add q 2))) (b (jsx-name-end s a)) (z (jsx-blank s b)))
         (if (if (%eq? (text-in s a b) name) (%eq (byte s z) 62) #f)
           (%cons now (%add z 1))
           (fail (cat (list "the tag " name " is not closed"))))))
      (else (let ((r (jsx-element cx s q))) (jsx-children cx s name (%cdr r) (%cons (%car r) now)))))))
(define (jsx-text-end s p) (-> (Source int) int)
  (let ((c (byte s p)))
    (cond
      ((%lt c 0) (fail "a tag is not closed"))
      ((if (%eq c 60) 1 (%eq c 123)) p)
      ((if (%eq c 62) 1 (%eq c 125)) (unexpected))
      (else (jsx-text-end s (%add p 1))))))
(define (jsx-lines text from got) (-> (sym int (seq sym)) (seq sym))
  (let* ((at (%find text "\n" from))
         (last (%lt at 0))
         (end (if last (%byte-len text) at))
         (left (if (%eq from 0) 0 (jsx-past text from end 1)))
         (right (if last end (%add (jsx-past text (%sub end 1) (%sub from 1) -1) 1)))
         (now
           (cond
             ((%le right left) got)
             ((%null? got) (list (jsx-decoded (%slice text left right))))
             (else (%cons (jsx-decoded (%slice text left right)) (%cons " " got))))))
    (if last (rev now) (jsx-lines text (%add at 1) now))))
(define (jsx-gap? c) (if (space? c) #t (%eq c 13)))
(define (jsx-past x i end by) (-> (sym int int int) int)
  (if (if (%eq i end) #f (jsx-gap? (%symbyte x i))) (jsx-past x (%add i by) end by) i))
(define (jsx-decoded x) (-> (sym) sym) (if (%lt (%find x "&" 0) 0) x (cat (rev (jsx-pieces x 0 0 (quote ()))))))
(define (jsx-pieces x from look got) (-> (sym int int (seq sym)) (seq sym))
  (let* ((a (%find x "&" look)) (b (if (%lt a 0) -1 (%find x ";" a))))
    (if (%lt b 0)
      (%cons (%slice x from (%byte-len x)) got)
      (let ((cp (jsx-entity (%slice x (%add a 1) b))))
        (if (%lt cp 0)
          (jsx-pieces x from (%add a 1) got)
          (jsx-pieces x (%add b 1) (%add b 1)
            (%cons (%symbytes (rev (utf8-push cp (quote ())))) (%cons (%slice x from a) got))))))))
(define (jsx-entity n) (-> (sym) int)
  (cond
    ((starts? "#x" n) (jsx-number n 2 16 0))
    ((starts? "#" n) (jsx-number n 1 10 0))
    (else
      (let ((at (%find JSX-ENTITIES (cat (list " " n ":")) 0)))
        (if (if (%lt at 0) #t (%eq? n ""))
          -1
          (let ((from (%add at (%add (%byte-len n) 2))))
            (jsx-number (%slice JSX-ENTITIES from (%find JSX-ENTITIES " " from)) 0 10 0)))))))
(define (jsx-number x i base n) (-> (sym int int int) int)
  (let ((c (%symbyte x i)))
    (cond
      ((%lt c 0) (if (if (%eq i 0) #t (%lt 1114111 n)) -1 n))
      ((if (%eq base 16) (xdigit? c) (digit? c))
       (if (%lt 1114111 n) -1 (jsx-number x (%add i 1) base (%add (%mul n base) (xvalue c)))))
      (else -1))))
(define (jsx-needs src body) (-> (sym (seq Stmt)) (seq Stmt))
  (let ((used (ts-asked body (quote (%jsx %jsxs %Fragment)))))
    (if (if (nm-has? used (quote %jsx)) #t (nm-has? used (quote %jsxs)))
      (%cons
        (Import (str-of (jsx-source src))
          (map (fn (n) (ImpSpec (str-of (%symcat "%" n)) (str-of n) 0))
            (keep (fn (n) (nm-has? used (%symcat "%" n))) (quote (jsx jsxs Fragment))))
          0 (quote ()) 0)
        body)
      body)))
(define (jsx-source src) (-> (sym) sym)
  (let* ((mark "@jsxImportSource ")
         (at (%find src mark 0))
         (from (%add at (%byte-len mark)))
         (end (jsx-word-end src from)))
    (if (%lt at 0)
      "react/jsx-runtime"
      (let ((name (%slice src from end))) (cat (list name "/jsx-runtime" (if (starts? "." name) ".ts" "")))))))
(define (jsx-word-end src i) (-> (sym int) int) (if (%lt 32 (%symbyte src i)) (jsx-word-end src (%add i 1)) i))
(define JSX-ENTITIES
  " quot:34 amp:38 apos:39 lt:60 gt:62 nbsp:160 iexcl:161 cent:162 pound:163 curren:164 yen:165 brvbar:166 sect:167 \
   uml:168 copy:169 ordf:170 laquo:171 not:172 shy:173 reg:174 macr:175 deg:176 plusmn:177 sup2:178 sup3:179 acute:180 \
   micro:181 para:182 middot:183 cedil:184 sup1:185 ordm:186 raquo:187 frac14:188 frac12:189 frac34:190 iquest:191 \
   Agrave:192 Aacute:193 Acirc:194 Atilde:195 Auml:196 Aring:197 AElig:198 Ccedil:199 Egrave:200 Eacute:201 Ecirc:202 \
   Euml:203 Igrave:204 Iacute:205 Icirc:206 Iuml:207 ETH:208 Ntilde:209 Ograve:210 Oacute:211 Ocirc:212 Otilde:213 \
   Ouml:214 times:215 Oslash:216 Ugrave:217 Uacute:218 Ucirc:219 Uuml:220 Yacute:221 THORN:222 szlig:223 agrave:224 \
   aacute:225 acirc:226 atilde:227 auml:228 aring:229 aelig:230 ccedil:231 egrave:232 eacute:233 ecirc:234 euml:235 \
   igrave:236 iacute:237 icirc:238 iuml:239 eth:240 ntilde:241 ograve:242 oacute:243 ocirc:244 otilde:245 ouml:246 \
   divide:247 oslash:248 ugrave:249 uacute:250 ucirc:251 uuml:252 yacute:253 thorn:254 yuml:255 OElig:338 oelig:339 \
   Scaron:352 scaron:353 Yuml:376 fnof:402 circ:710 tilde:732 Alpha:913 Beta:914 Gamma:915 Delta:916 Epsilon:917 \
   Zeta:918 Eta:919 Theta:920 Iota:921 Kappa:922 Lambda:923 Mu:924 Nu:925 Xi:926 Omicron:927 Pi:928 Rho:929 Sigma:931 \
   Tau:932 Upsilon:933 Phi:934 Chi:935 Psi:936 Omega:937 alpha:945 beta:946 gamma:947 delta:948 epsilon:949 zeta:950 \
   eta:951 theta:952 iota:953 kappa:954 lambda:955 mu:956 nu:957 xi:958 omicron:959 pi:960 rho:961 sigmaf:962 \
   sigma:963 tau:964 upsilon:965 phi:966 chi:967 psi:968 omega:969 thetasym:977 upsih:978 piv:982 ensp:8194 emsp:8195 \
   thinsp:8201 zwnj:8204 zwj:8205 lrm:8206 rlm:8207 ndash:8211 mdash:8212 lsquo:8216 rsquo:8217 sbquo:8218 ldquo:8220 \
   rdquo:8221 bdquo:8222 dagger:8224 Dagger:8225 bull:8226 hellip:8230 permil:8240 prime:8242 Prime:8243 lsaquo:8249 \
   rsaquo:8250 oline:8254 frasl:8260 euro:8364 image:8465 weierp:8472 real:8476 trade:8482 alefsym:8501 larr:8592 \
   uarr:8593 rarr:8594 darr:8595 harr:8596 crarr:8629 lArr:8656 uArr:8657 rArr:8658 dArr:8659 hArr:8660 forall:8704 \
   part:8706 exist:8707 empty:8709 nabla:8711 isin:8712 notin:8713 ni:8715 prod:8719 sum:8721 minus:8722 lowast:8727 \
   radic:8730 prop:8733 infin:8734 ang:8736 and:8743 or:8744 cap:8745 cup:8746 int:8747 there4:8756 sim:8764 cong:8773 \
   asymp:8776 ne:8800 equiv:8801 le:8804 ge:8805 sub:8834 sup:8835 nsub:8836 sube:8838 supe:8839 oplus:8853 \
   otimes:8855 perp:8869 sdot:8901 lceil:8968 rceil:8969 lfloor:8970 rfloor:8971 lang:9001 rang:9002 loz:9674 \
   spades:9824 clubs:9827 hearts:9829 diams:9830 ")
