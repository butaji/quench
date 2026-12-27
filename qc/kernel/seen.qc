(define (blank-at n) (-> (int) int)
  (let ((p (os-map 0 (paged (%add n PAGES)) 3))) (if (%lt p 1) (quit "no room to cut the program") p)))
(define (num-end at) (-> (int) int) (if (%lt (%read 1 at) 128) (%add at 1) (num-end (%add at 1))))
(define (num-of at) (-> (int) int)
  (let ((b (%read 1 at))) (if (%lt b 128) b (%add (%and b 127) (%shl (num-of (%add at 1)) 7)))))
(define (nums-end at n) (-> (int int) int) (if (%eq n 0) at (nums-end (num-end at) (%sub n 1))))
(define (far-of p) (-> (int) int) (%sub (%xor (%and (%word p) OS-LOW) 2147483648) 2147483648))
(define (words-same! p end to) (-> (int int int) int)
  (if (%lt p end) (begin (%write 8 to (%read 8 p)) (words-same! (%add p 8) end (%add to 8))) 0))
(define (bytes-same! p end to) (-> (int int int) int)
  (if (%lt p end) (begin (%write 1 to (%read 1 p)) (bytes-same! (%add p 1) end (%add to 1))) 0))
(define (whole-file f) (-> (sym) sym) (match (image-span f) ((Span fd at n) (part fd at n))))
(define (word-at xs n) (-> ((seq sym) int) sym)
  (if (%null? xs) (quit "a word is missing") (if (%eq n 0) (%car xs) (word-at (%cdr xs) (%sub n 1)))))
(define TRAP 5)
(define FAULT 11)
(define TRAP-BYTE 204)
(define TRAP-INSN 3558866944)
(define TRAP-FLAGS 1275068420)
(define TRAP-ROOM 65536)
(define TRAP-HEAD (quote (72 139 130 168 0 0 0 72 255 200 72 137 130 168 0 0 0 72 185)))
(define TRAP-TAIL (quote (138 12 8 136 8 195 184 15 0 0 0 15 5)))
(define TRAP-BACK 33)
(define ARM-BACK 40)
(define ARM-FLUSH 56)
(define MAC-WORDS
  (quote (2847767549 2835436531 4177531893 4181727305 4181756211 1476395764 3094637173 1476395809 3506439202 2317484640
           3531604066 3531606352 3556773889 3103785589 1476395585 3506439202 2317484640 3531604130 3531606352 3556773889
           2853372896 3531604097 1476395280 3594453504 4181726197 2839630835 2831383549 3596551104)))
(define LINUX-ARM-WORDS
  (quote (4181777472 1476395361 3093391362 3103784962 3574299424 3573758879 3574297888 3573758879 3573759967 3596551104
           3531608424 3556769793)))
(define ARM-FLUSH-WORDS
  (quote (2852127714 2332098561 3942711327 1409286274 3574299424 2432712704 402653180 3573758879 3942711391 1409286274
           3574297890 2432712770 402653180 3573758879 3573759967 3596551104)))
(define SHARED-HERE (if (%eq TARGET-OS OS-MAC) 4113 49))
(define ALL-RIGHTS 7)
(define KILLED-BY 127)
(define (bytes-to! at bs) (-> (int (seq int)) int)
  (if (%null? bs) at (begin (%write 1 at (%car bs)) (bytes-to! (%add at 1) (%cdr bs)))))
(define (words-to! at ws) (-> (int (seq int)) int)
  (if (%null? ws) at (begin (%write 4 at (%car ws)) (words-to! (%add at 4) (%cdr ws)))))
(define (each-place go at end i) (-> ((-> (int int int int) int) int int int) int)
  (if (%lt at end)
    (let* ((sized (num-end at)) (counted (num-end sized)) (sites (num-end counted)) (n (num-of counted)))
      (begin (go (num-of at) i sites n) (each-place go (nums-end sites n) end (%add i 1))))
    0))
(define (each-aim go code size p at n) (-> ((-> (int) int) int int int int int) int)
  (if (if (%eq n 0) #t (%eq TARGET-ARCH ARCH-ARM64))
    0
    (let ((site (num-of at)))
      (begin
        (if (%eq (%and site 31) 0)
          (let* ((from (%add p (%shr site 5))) (to (%add (%add from 4) (far-of (%add code from)))))
            (if (if (%lt -1 to) (%lt to size) #f) (go to) 0))
          0)
        (each-aim go code size p (num-end at) (%sub n 1))))))
(define (piece-back owner to) (-> (int int) int)
  (let ((i (%read 4 (%add owner (%and to -4))))) (if (%eq i 0) (piece-back owner (%sub to 4)) (%sub i 1))))
(define (trap-page! code copy) (-> (int int) int)
  (let ((page (os-map 0 PAGES 3)))
    (begin
      (cond
        ((%eq TARGET-OS OS-MAC)
         (let ((ic (os-c-named (quote "sys_icache_invalidate"))))
           (begin
             (if (%lt ic 1) (quit "cannot find sys_icache_invalidate") 0)
             (words-to! page MAC-WORDS)
             (%write 8 (%add page 112) (%sub copy code))
             (%write 8 (%add page 120) ic)
             (%write 8 (%add page 128) PAGE-SIZE))))
        ((%eq TARGET-ARCH ARCH-ARM64)
         (begin
           (words-to! page LINUX-ARM-WORDS)
           (%write 8 (%add page 48) (%sub copy code))
           (words-to! (%add page ARM-FLUSH) ARM-FLUSH-WORDS)))
        (else
          (let ((far (bytes-to! page TRAP-HEAD)))
            (begin (%write 8 far (%sub copy code)) (bytes-to! (%add far 8) TRAP-TAIL)))))
      (os-runs page PAGES)
      page)))
(define (trap-sig! page) (-> (int) int)
  (let ((alt (%bytes-new 24)))
    (begin
      (%put64 alt 0 (os-map 0 TRAP-ROOM 3))
      (%put64 alt (if (%eq TARGET-OS OS-MAC) 8 16) TRAP-ROOM)
      (%syscall SYS-SIGALTSTACK (os-text alt) 0 0 0 0)
      (if (%eq TARGET-OS OS-MAC)
        (let ((f (os-c-named (quote "sigaction"))) (act (%bytes-new 16)))
          (begin
            (if (%lt f 1) (quit "cannot find sigaction") 0)
            (%put64 act 0 page)
            (%put32 act 12 81)
            (os-c-int-text f TRAP act)))
        (let ((act (%bytes-new 32)))
          (begin
            (%put64 act 0 page)
            (%put64 act 8 TRAP-FLAGS)
            (%put64 act 16 (%add page (if (%eq TARGET-ARCH ARCH-ARM64) ARM-BACK TRAP-BACK)))
            (%syscall SYS-SIGACTION TRAP (os-text act) 0 8 0)))))))
(define (trapped! code n) (-> (int int) int)
  (let ((copy (blank-at n)))
    (begin
      (words-same! code (%add code n) copy)
      (os-map-file code (paged n) (if (%eq TARGET-OS OS-MAC) 3 ALL-RIGHTS) SHARED-HERE -1 0)
      (words-same! copy (%add copy n) code)
      (let ((page (trap-page! code copy))) (begin (trap-sig! page) page)))))
(define (wait-for child ended) (-> (int sym) int) (%syscall SYS-WAIT4 child (os-text ended) 0 0 0))
(define (waited-for child wrong) (-> (int int) int)
  (let ((ended (%bytes-new 8)))
    (begin
      (wait-for child ended)
      (if (%eq (%and (%get32 ended 0) wrong) 0) 0 (quit "the program that shows what a run enters failed")))))
(define (trap-set! p) (-> (int) int)
  (begin (if (%eq TARGET-ARCH ARCH-ARM64) (%write 4 p TRAP-INSN) (%write 1 p TRAP-BYTE)) 0))
(define (trap-left? p) (-> (int) truth)
  (if (%eq TARGET-ARCH ARCH-ARM64) (%eq (%read 4 p) TRAP-INSN) (%eq (%read 1 p) TRAP-BYTE)))
(define (trap-ready! code n page) (-> (int int int) int)
  (cond
    ((%eq TARGET-OS OS-MAC) (begin (os-guard code (paged n) 5) (os-icache-flush code n)))
    ((%eq TARGET-ARCH ARCH-ARM64) (os-c (%add page ARM-FLUSH) (os-ready (%cons code (%cons n (quote ()))))))
    (else 0)))
(define (met-told out code n at end aims) (-> (sym int int int int (-> ((-> (int) int) int int int) int)) never)
  (let ((owner (blank-at (%add n 4))) (met (blank-at n)) (all (%alloc 1)))
    (begin
      (%store all 0 (quote ()))
      (%write 4 owner 1)
      (each-place (fn (p i _ _) (begin (%write 4 (%add owner (%and p -4)) (%add i 1)) 0)) at end 0)
      (each-place
        (fn (p i sites k)
          (begin
            (if (trap-left? (%add code p)) 0 (%write 1 (%add met i) 1))
            (aims (fn (to) (begin (if (trap-left? (%add code to)) 0 (%write 1 (%add met (piece-back owner to)) 1)) 0)) p
              sites k)))
        at end 0)
      (each-place
        (fn (_ i _ _)
          (if (%eq (%read 1 (%add met i)) 0)
            0
            (begin (%store all 0 (%cons " " (%cons (%sys-text i) (%load all 0)))) 0)))
        at end 0)
      (let* ((t (%symbytes (%cons "(" (%cons (%symbytes (%load all 0)) (%cons ")" (quote ()))))))
             (fd (os-file out TO-WRITE)))
        (begin (write-at fd (os-text t) (%byte-len t) 0) (%exit 0))))))
(define (seen-in out from own go) (-> (sym sym sym (-> () never)) never)
  (let* ((code (%get64 from HEAD-CODE-AT))
         (n (%get64 from HEAD-CODE))
         (at (os-text own))
         (end (%add at (%byte-len own)))
         (page (trapped! code n))
         (aims (fn (go p sites k) (each-aim go code n p sites k))))
    (begin
      (each-place
        (fn (p _ sites k) (begin (trap-set! (%add code p)) (aims (fn (to) (trap-set! (%add code to))) p sites k))) at
        end 0)
      (trap-ready! code n page)
      (let ((child (os-fork)))
        (cond
          ((%lt child 0) (quit "cannot fork"))
          ((%eq child 0) (go))
          (else (begin (waited-for child KILLED-BY) (met-told out code n at end aims))))))))
(define NOTE-CODE
  (quote (273058636 1287752013 66192683 994836480 258821 1299608320 3242836617 3511225578 352537826 1008 1220577612
           1208215745 64621963 256376832 108134827 46612838 1097203712 2169045759 4293918945 2168547071 1929635898
           93014041 964 3305999688 1275068419 1220611209 61998591 2323709952 176 256 3201272140 4096 954 702464 84869120
           9158595 3887595520 251658240 2149519109 0 11575937 4278124544 2336817151 225029 3229960192 4282918260
           92883144 864 1628278088 1207959555 3200334987 4096 179884593 251658240 3285183237 4202255 4024 1711607552
           8658703 0 152906572 1275068419 50994491 1366491136 1381390160 1222150476 1208215745 50216331 256376832
           2169046955 4293918947 898320639 740 1222519116 65153 91619329 16777406 3750317056 3242001224 3120562178 3
           2744 84889856 1600019033 1718010712 2216628014 0 2035456 2425393296 2425393296 2425393296 2425393296
           2425393296 2425393296 234390416 4286777973 2200990731 729023999 3908798793 4294967136 3908274505 4294967128
           3906177353 4294967120 3906177357 4294967112 3905128781 4294967104 834864399 2425406400)))
(define NOTE-TRAP 160)
(define NOTE-BACK 224)
(define NOTE-SYS 352)
(define NOTE-DATA 1024)
(define SYS-MOVES 25)
(define SYS-ENDS 12780815)
(define NOTES-BEFORE 134217728)
(define MAC-FAULT 10)
(define MAC-NOTE-TRAP 320)
(define MAC-NOTE-SYS 608)
(define MAC-NOTE-BODY 704)
(define MAC-NOTE-DATA 16384)
(define MAC-NOTE-WORDS
  (quote (2847767549 2835436531 2835504117 268566451 4181724201 2839555690 3406430508 3943367071 1409288258 3544645005
           2457667982 3544448462 1384120367 449716719 4181723760 946694673 705626673 942500369 3107991150 2597201293
           4181724783 2020440560 4181727854 3506439633 2318467380 1896849951 1409287394 285214224 2016246256 4181727305
           4181756213 2432701109 2839785066 3943301823 1409287139 3943367359 1409287074 4181731946 2432787051 4163533172
           2432697674 4177537642 4181725802 3944022367 1409286816 4177531509 3107979947 3103795819 2318467744 2853045217
           3531604066 3531606352 3556773889 1384120331 1924826123 3103785643 2318467744 2853045217 3531604130 3531606352
           3556773889 2853503968 3531604097 4181730928 3594453504 2853438432 4181727841 3531604066 3531606352 3556773889
           2839698421 2839630835 2831383549 3596551104 3531608416 3531604016 3556773889 3573751839 3573751839 3573751839
           2847767549 2835436531 2835504117 268563891 4181725813 3019899541 3107990134 4177531519 4181727854 3506439633
           2318467744 2853045217 3531604066 3531606352 3556773889 3103785654 2318467744 2853045217 3531604130 3531606352
           3556773889 2853503968 3531604097 4181730928 3594453504 4181731956 3019899252 2432787061 4181727862 3506439828
           4168383136 2853569505 3531603970 3531606352 3556773889 3053453140 4177537663 2839698421 2839630835 2831383549
           3596551104 3573751839 3573751839 3573751839 268562570 2839556427 3406496045 3943432639 1409286818 3544645038
           2457668015 3544448495 1384120368 449782288 4181723473 946760232 705691912 942565928 4181727566 3506439631
           2318336429 3406627212 3533701166 3943563679 2593010049 2332885344 3531604066 3531606352 3556773889 3596551104
           3573751839 3573751839 4043356191 1409286369 4043319359 1409287168 4043320383 1409287104 4043314239 1409287040
           2847702013 2835417056 2835484642 2835552228 2852193257 2550136791 4181726185 2550136789 4181727209 2550136787
           4181728233 2550136785 2839746532 2839678946 2839611360 2831449085 0 0 0 0 0 0 0 0 0 0 0 3531603968
           3596551104)))
(define (sys-end-in p end) (-> (int int) int)
  (cond
    ((%le end p) (quit "the image has no call of the system"))
    ((%eq (%and (%word p) 16777215) SYS-ENDS) p)
    (else (sys-end-in (%add p 1) end))))
(define (sys-mac-in p end) (-> (int int) int)
  (cond
    ((%le end (%add p 44)) (quit "the image has no call of the system"))
    ((if (%eq (%read 4 p) 2852127728)
       (if (%eq (%read 4 (%add p 4)) 2852193248)
         (if (%eq (%read 4 (%add p 28)) 3556773889) (%eq (%read 4 (%add p 40)) 3596551104) #f)
         #f)
       #f)
     p)
    (else (sys-mac-in (%add p 4) end))))
(define (code-opened! code n) (-> (int int) int)
  (let ((copy (blank-at n)))
    (begin
      (words-same! code (%add code n) copy)
      (os-map-file code (paged n) (if (%eq TARGET-OS OS-MAC) 3 ALL-RIGHTS) SHARED-HERE -1 0)
      (words-same! copy (%add copy n) code))))
(define (sig-to! sig page at) (-> (int int int) int)
  (if (%eq TARGET-OS OS-MAC)
    (let ((f (os-c-named (quote "sigaction"))) (act (%bytes-new 16)))
      (begin
        (if (%lt f 1) (quit "cannot find sigaction") 0)
        (%put64 act 0 (%add page at))
        (%put32 act 12 81)
        (os-c-int-text f sig act)))
    (let ((act (%bytes-new 32)))
      (begin
        (%put64 act 0 (%add page at))
        (%put64 act 8 TRAP-FLAGS)
        (%put64 act 16 (%add page NOTE-BACK))
        (%syscall SYS-SIGACTION sig (os-text act) 0 8 0)))))
(define (sys-noted! code n page) (-> (int int int) int)
  (if (%eq TARGET-OS OS-MAC)
    (let ((from (sys-mac-in code (%add code n))))
      (begin
        (bytes-same! from (%add from 44) (%add page MAC-NOTE-BODY))
        (%write 4 from (%or 335544320 (%and (%shr (%sub (%add page MAC-NOTE-SYS) from) 2) 67108863)))
        0))
    (let* ((end (sys-end-in code (%add code n))) (from (%sub end SYS-MOVES)))
      (begin
        (bytes-same! from end (%add page NOTE-SYS))
        (%write 1 from 233)
        (%write 4 (%add from 1) (%and (%sub (%add page NOTE-SYS) (%add from 5)) OS-LOW))))))
(define NOTERS 4)
(define (pages-shut! at end) (-> (int int) int)
  (if (%lt at end) (begin (os-guard at PAGES 0) (pages-shut! (%add at (%mul NOTERS PAGES)) end)) 0))
(define (mac-words-noted! code n lo size bits) (-> (int int int int int) int)
  (let* ((page (os-map (%sub code (%mul 16 PAGES)) (%mul 2 PAGES) 3))
         (data (%add page MAC-NOTE-DATA))
         (ic (os-c-named (quote "sys_icache_invalidate")))
         (alt (os-map 0 TRAP-ROOM 3))
         (st (%bytes-new 24)))
    (begin
      (if (%lt page 1) (quit (%symcat "no page " (%sys-text page))) 0)
      (if (%lt ic 1) (quit "cannot find sys_icache_invalidate") 0)
      (%put64 st 0 alt)
      (%put64 st 8 TRAP-ROOM)
      (%syscall SYS-SIGALTSTACK (os-text st) 0 0 0 0)
      (words-to! page MAC-NOTE-WORDS)
      (%write 8 data lo)
      (%write 8 (%add data 8) size)
      (%write 8 (%add data 16) bits)
      (%write 8 (%add data 24) (blank-at (%shr size 11)))
      (%write 4 (%add data 44) PAGE-SHIFT)
      (%write 8 (%add data 48) PAGES)
      (%write 8 (%add data 56) code)
      (%write 8 (%add data 64) (%add code n))
      (%write 8 (%add data 72) ic)
      (code-opened! code n)
      (sys-noted! code n page)
      (os-guard page PAGES 5)
      (os-icache-flush page PAGES)
      (os-guard code (paged n) 5)
      (os-icache-flush code n)
      (sig-to! MAC-FAULT page 0)
      (sig-to! FAULT page 0)
      (sig-to! TRAP page MAC-NOTE-TRAP)
      alt)))
(define (words-noted! statics code n lo size bits) (-> (int int int int int int) int)
  (if (%eq TARGET-OS OS-MAC)
    (state-set! statics S-ALT (mac-words-noted! code n lo size bits))
    (let* ((page (os-map (%sub code (%mul 16 PAGES)) PAGES 3)) (data (%add page NOTE-DATA)))
      (begin
        (words-to! page NOTE-CODE)
        (%write 8 data lo)
        (%write 8 (%add data 8) size)
        (%write 8 (%add data 16) bits)
        (%write 8 (%add data 24) (blank-at (%shr size 11)))
        (os-guard page PAGES ALL-RIGHTS)
        (code-opened! code n)
        (sys-noted! code n page)
        (sig-to! FAULT page 0)
        (sig-to! TRAP page NOTE-TRAP)))))
(define (notes-joined! at end room) (-> (int int int) int)
  (if (%lt at end) (begin (%write 4 at (noted-by-any at room NOTERS)) (notes-joined! (%add at 4) end room)) 0))
(define (noted-by-any at room n) (-> (int int int) int)
  (if (%eq n 0) 0 (%or (%read 4 at) (noted-by-any (%add at room) room (%sub n 1)))))
(define (used-in out from go) (-> (sym sym (-> () never)) never)
  (let* ((base (%get64 from HEAD-STATICS-AT))
         (lo (%add base (%mul 2 PART-GAP)))
         (size (%sub (place-of base S-FRONTIER) lo))
         (len (%shl (%shr (%add size 511) 9) 3))
         (room (paged (%add len 64)))
         (bits (os-map-file (%sub (%get64 from HEAD-CODE-AT) NOTES-BEFORE) (%mul NOTERS room) 3 SHARED-HERE -1 0)))
    (begin
      (each (fn (child) (waited-for child KILLED-BY))
        (map-int
          (fn (i)
            (let ((child (os-fork)))
              (cond
                ((%lt child 0) (quit "cannot fork"))
                ((%eq child 0)
                 (begin
                   (words-noted! base (%get64 from HEAD-CODE-AT) (%get64 from HEAD-CODE) lo (paged size)
                     (%add bits (%mul i room)))
                   (pages-shut! (%add lo (%mul i PAGES)) (%add lo size))
                   (go)))
                (else child))))
          0 NOTERS))
      (notes-joined! bits (%add bits len) room)
      (let ((fd (os-file out TO-WRITE))) (begin (write-at fd bits len 0) (%exit 0))))))
(define MERGED "merged")
(define (least-put! at len k n w) (-> (int int int int int) int)
  (if (%eq k 0)
    0
    (let ((here (%add at (%mul (%sub n k) len))))
      (begin
        (%write 4 here
          (%or (%read 4 here) (if (%eq k 1) w (%and w (%read 4 (%add at (%mul (%sub n (%sub k 1)) len)))))))
        (least-put! at len (%sub k 1) n w)))))
(define (run-merged! p end at len n) (-> (int int int int int) int)
  (if (%lt p end)
    (let ((w (%read 4 p)))
      (begin (if (%eq w 0) 0 (least-put! at len n n w)) (run-merged! (%add p 4) end (%add at 4) len n)))
    0))
(define (runs-merged! runs at len n) (-> ((seq sym) int int int) int)
  (if (%null? runs)
    0
    (let ((from (os-text (whole-file (%car runs)))))
      (begin (run-merged! from (%add from len) at len n) (runs-merged! (%cdr runs) at len n)))))
(define (last-again! at len n) (-> (int int int) int)
  (if (%lt n PACK-TIERS)
    (begin
      (words-same! (%add at (%mul (%sub n 1) len)) (%add at (%mul n len)) (%add at (%mul n len)))
      (last-again! at len (%add n 1)))
    0))
(define (runs-merged out runs) (-> (sym (seq sym)) never)
  (let* ((size (%byte-len (whole-file (word-at runs 0))))
         (n (len runs))
         (at (blank-at (%mul PACK-TIERS size)))
         (fd (os-file out TO-WRITE)))
    (begin (runs-merged! runs at size n) (last-again! at size n) (write-at fd at (%mul PACK-TIERS size) 0) (%exit 0))))
(define HEAP-ONLY "heap")
(define (seen-asked args) (-> ((seq sym)) int)
  (let* ((run (word-at args 0)) (own (word-at args 1)) (out (word-at args 2)) (fd (os-file run TO-READ)))
    (if (%lt fd 0)
      (quit (%symcat run (%symcat ": " (os-error fd))))
      (let ((from (part fd 0 88)))
        (mapped (Span fd 0 (size-of fd)) (rest-of (rest-of args)) nothing-first
          (fn (w apply)
            (let ((go (fn () (said w apply))))
              (if (%eq? own HEAP-ONLY) (used-in out from go) (seen-in out from (whole-file own) go)))))))))
(define RUNS-END "--")
(define ANY-END 65535)
(define (one-run args) (-> ((seq sym)) (seq sym))
  (if (first-is? args RUNS-END) (quote ()) (if (%null? args) args (%cons (%car args) (one-run (%cdr args))))))
(define (runs-after args) (-> ((seq sym)) (seq sym))
  (if (%null? args) args (if (first-is? args RUNS-END) (%cdr args) (runs-after (%cdr args)))))
(define (seen-each args) (-> ((seq sym)) int)
  (if (%null? args)
    (%exit 0)
    (let ((child (os-fork)))
      (if (%eq child 0) (seen-asked (one-run args)) (begin (waited-for child ANY-END) (seen-each (runs-after args)))))))
