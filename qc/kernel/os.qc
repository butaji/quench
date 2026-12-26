;; The ops that have a QC body: `(%sys-read p)` in a printed program is a call of os.sys-read. Below them there is one
;; op, %syscall.
(SYS-READ (if (%eq TARGET-OS OS-MAC) 3 (if (%eq TARGET-ARCH ARCH-ARM64) 63 0)))
(SYS-WRITE (if (%eq TARGET-OS OS-MAC) 4 (if (%eq TARGET-ARCH ARCH-ARM64) 64 1)))
(SYS-RLIMIT (if (%eq TARGET-OS OS-MAC) 194 (if (%eq TARGET-ARCH ARCH-ARM64) 163 97)))
(SYS-SHUT (if (%eq TARGET-OS OS-MAC) 6 (if (%eq TARGET-ARCH ARCH-ARM64) 57 3)))
(SYS-SEEK (if (%eq TARGET-OS OS-MAC) 199 (if (%eq TARGET-ARCH ARCH-ARM64) 62 8)))
(SYS-MMAP (if (%eq TARGET-OS OS-MAC) 197 (if (%eq TARGET-ARCH ARCH-ARM64) 222 9)))
(SYS-MPROTECT (if (%eq TARGET-OS OS-MAC) 74 (if (%eq TARGET-ARCH ARCH-ARM64) 226 10)))
(SYS-SIGACTION (if (%eq TARGET-OS OS-MAC) 46 (if (%eq TARGET-ARCH ARCH-ARM64) 134 13)))
(SYS-SIGALTSTACK (if (%eq TARGET-OS OS-MAC) 53 (if (%eq TARGET-ARCH ARCH-ARM64) 132 131)))
(SYS-PREAD (if (%eq TARGET-OS OS-MAC) 153 (if (%eq TARGET-ARCH ARCH-ARM64) 67 17)))
(SYS-PWRITE (if (%eq TARGET-OS OS-MAC) 154 (if (%eq TARGET-ARCH ARCH-ARM64) 68 18)))
(SYS-TRUNCATE (if (%eq TARGET-OS OS-MAC) 201 (if (%eq TARGET-ARCH ARCH-ARM64) 46 77)))
(SYS-MADVISE (if (%eq TARGET-OS OS-MAC) 75 (if (%eq TARGET-ARCH ARCH-ARM64) 233 28)))
(SYS-FLOCK (if (%eq TARGET-OS OS-MAC) 131 (if (%eq TARGET-ARCH ARCH-ARM64) 32 73)))
(SYS-CHDIR (if (%eq TARGET-OS OS-MAC) 12 (if (%eq TARGET-ARCH ARCH-ARM64) 49 80)))
(SYS-LIST (if (%eq TARGET-OS OS-MAC) 344 (if (%eq TARGET-ARCH ARCH-ARM64) 61 217)))
(SYS-CLOCK (if (%eq TARGET-OS OS-MAC) 116 (if (%eq TARGET-ARCH ARCH-ARM64) 113 228)))
(SYS-EXIT (if (%eq TARGET-OS OS-MAC) 1 (if (%eq TARGET-ARCH ARCH-ARM64) 94 231)))
(SYS-READLINK (if (%eq TARGET-OS OS-MAC) 473 (if (%eq TARGET-ARCH ARCH-ARM64) 78 267)))
(SYS-EXEC (if (%eq TARGET-OS OS-MAC) 59 (if (%eq TARGET-ARCH ARCH-ARM64) 221 59)))
(SYS-OPEN (if (%eq TARGET-OS OS-MAC) 463 (if (%eq TARGET-ARCH ARCH-ARM64) 56 257)))
(SYS-FSTAT (if (%eq TARGET-OS OS-MAC) 339 (if (%eq TARGET-ARCH ARCH-ARM64) 80 5)))
(SYS-UNLINK (if (%eq TARGET-OS OS-MAC) 472 (if (%eq TARGET-ARCH ARCH-ARM64) 35 263)))
(SYS-RENAME (if (%eq TARGET-OS OS-MAC) 465 (if (%eq TARGET-ARCH ARCH-ARM64) 276 264)))
(SYS-GETCWD (if (%eq TARGET-OS OS-MAC) 0 (if (%eq TARGET-ARCH ARCH-ARM64) 17 79)))
(HERE (if (%eq TARGET-OS OS-MAC) -2 -100))
(os-changes (quote ((os-fields b))))
(TO-READ (if (%eq TARGET-OS OS-MAC) 16777216 524288))
(TO-WRITE (if (%eq TARGET-OS OS-MAC) 16778753 524865))
(TO-KEEP (if (%eq TARGET-OS OS-MAC) 16777730 524354))
(TO-GROW (if (%eq TARGET-OS OS-MAC) 16777738 525378))
(LOW-BYTES 72340172838076673)
(BYTE-PLACES 283686952306183)
(os-zeros
  (fn (p e)
    (if (%lt (%add p 24) e)
      (let ((z (%block-at 0 0))
            (a (%poke p z))
            (b (%poke (%add p 8) z))
            (c (%poke (%add p 16) z))
            (d (%poke (%add p 24) z)))
        (os-zeros (%add p 32) e))
      (os-zeros-last p e))))
(os-zeros-last (fn (p e) (if (%lt p e) (let ((z (%poke p (%block-at 0 0)))) (os-zeros-last (%add p WORD-BYTES) e)) 0)))
(os-kind! (fn (a k) (%poke a (%add (%sub (%word a) (%read 1 a)) k))))
(os-text (fn (s) (%add (%addr s) 24)))
(os.bytes-new
  (fn (n)
    (if (%lt n LARGE-TEXT)
      (let ((b (%blank n)) (a (%add (%addr b) 24)) (z (os-zeros a (%add a n)))) b)
      (let ((a (os-large-room (%add 24 (%and (%add n 7) -8)))) (l (%poke (%add a WORD-BYTES) n)))
        (%block-at (quote "") a)))))
;; A large text takes new pages: the system gives each one as zeros when it is first used, also where a file was mapped.
(FRESH-PAGES (if (%eq TARGET-OS OS-MAC) 4178 16434))
(MMAP-ANY (if (%eq TARGET-OS OS-MAC) 4162 16418))
(MMAP-HERE (if (%eq TARGET-OS OS-MAC) 4178 1064994))
(os-large-room
  (fn (all)
    (let ((a (heap-made all))
          (e (%add a all))
          (from (gc-up (%add a 24) SEG-PAGE))
          (to (%and e (%sub 0 SEG-PAGE)))
          (x (os-zeros (%add a 16) from))
          (y (os-zeros to e))
          (h (%poke a (%or (%shl (%sub (%shr all 3) 1) HDR-SIZE-SHIFT) K-STR)))
          (g (os-map-file from (%sub to from) 3 FRESH-PAGES -1 0)))
      a)))
(os-words (fn (from to e) (%move to from (%sub e from))))
(os.copy
  (fn (b)
    (if (if (%ptr? b) (%eq (%read 1 (%addr b)) K-STR) 0)
      (let ((c (%blank (%byte-len b)))
            (a (%addr b))
            (w (os-words (%add a WORD-BYTES) (%add (%addr c) WORD-BYTES) (%add a (%shl (%add 1 (os-block-size b)) 3)))))
        c)
      (%grown b (%len b) (quote ())))))
(os-move (fn (from i to j n) (%move (%add (os-text to) j) (%add (os-text from) i) n)))
(os-size
  (fn (xs n)
    (if (%eq? (%kind xs) (quote list))
      (os-size (%cdr xs) (%add n (if (%eq? (%kind (%car xs)) (quote sym)) (%byte-len (%car xs)) 1)))
      n)))
(os-pour
  (fn (xs to at)
    (if (%eq? (%kind xs) (quote list))
      (let ((x (%car xs)))
        (if (%eq? (%kind x) (quote sym))
          (let ((n (%byte-len x)) (m (os-move x 0 to at n))) (os-pour (%cdr xs) to (%add at n)))
          (let ((ok (if (%lt x 0) 0 (%lt x 256)))
                (b (if ok (%byte-set to at x) (os-die (quote "symbol byte out of range")))))
            (os-pour (%cdr xs) to (%add at 1)))))
      to)))
(os.symbytes (fn (xs) (let ((n (os-size xs 0))) (os-pour xs (%blank n) 0))))
(os-real (fn (s) (if (%ptr? s) s (if (%eq? s (quote #t)) (quote "#t") (quote "#f")))))
;; Eight bytes are asked at once which of them is the first byte of the word, and the search goes on at that one.
(os.find
  (fn (s n from)
    (let ((t (os-real s)) (w (os-real n)) (ln (%byte-len w)) (last (%sub (%byte-len t) ln)))
      (if (%eq ln 0) -1 (os-seek t (os-text t) w ln last (if (%lt from 0) 0 from) (%symbyte w 0))))))
(os-seek
  (fn (t a w ln last i c)
    (if (%lt last i)
      -1
      (if (%eq (%read 1 (%add a i)) c)
        (if (if (%eq ln 1) 1 (os-same t (%add i 1) w 1 ln)) i (os-seek t a w ln last (%add i 1) c))
        (os-seek t a w ln last (%add i (if (%lt (%add i 8) last) (os-first-in t i c) 1)) c)))))
(os-first-in (fn (t i c) (os-byte-at (%add (os-text t) i) c)))
(os-byte-at
  (fn (at c)
    (let ((x (%xor (%read 8 at) (%mul c LOW-BYTES)))
          (z (%and (%shr (%and (%sub x LOW-BYTES) (%xor x -1)) 7) LOW-BYTES)))
      (if (%eq z 0) 8 (%and (%shr (%mul (%and z (%sub 0 z)) BYTE-PLACES) 56) 7)))))
(os-same
  (fn (s i n j ln) (if (%lt j ln) (if (%eq (%symbyte s i) (%symbyte n j)) (os-same s (%add i 1) n (%add j 1) ln) 0) 1)))
(os-die (fn (why) (os-dies why)))
;; The words go out one by one, so an end takes no memory.
(os-dies (fn (why) (let ((a (os-put 1 (quote "error: ") 0)) (w (os-put 1 why 0))) (os.exit 1))))
(os.exit (fn (n) (let ((r (%syscall SYS-EXIT n 0 0 0 0))) (os.exit n))))
(os-path (fn (p) (os.symbytes (%cons (os-real p) (quote (0))))))
(os-file (fn (p how) (let ((path (os-path p))) (%syscall SYS-OPEN HERE (os-text path) how 438 0))))
(os-close (fn (fd) (%syscall SYS-SHUT fd 0 0 0 0)))
(os-fill
  (fn (fd t at)
    (let ((room (%sub (%byte-len t) at)) (n (if (%eq room 0) 0 (%syscall SYS-READ fd (%add (os-text t) at) room 0 0))))
      (if (%lt 0 n) (os-fill fd t (%add at n)) (if (%eq n -4) (os-fill fd t at) (if (%lt n 0) n at))))))
;; A file is read whole: into a text of its size, and on into one twice as large while there is more (what /proc shows
;; has no size).
(os-rest (fn (fd t) (let ((size (%byte-len t)) (at (os-fill fd t 0))) (os-more fd t size at))))
(os-more
  (fn (fd t size at)
    (if (%lt at 0)
      (quote ())
      (if (%lt at size)
        (%slice t 0 at)
        (let ((new (os.bytes-new (%add (%mul 2 size) 4096))) (m (os-move t 0 new 0 size)) (end (os-fill fd new size)))
          (os-more fd new (%byte-len new) end))))))
(os.sys-read
  (fn (p)
    (let ((fd (os-file p TO-READ)))
      (if (%lt fd 0)
        (quote ())
        (let ((n (os-fstat fd (if (%eq TARGET-OS OS-MAC) 96 48)))
              (t (os-rest fd (os.bytes-new (if (%lt n 0) 4096 (%add n 1)))))
              (c (os-close fd)))
          t)))))
(os-fstat
  (fn (fd at)
    (let ((b (os.bytes-new 144)) (r (%syscall SYS-FSTAT fd (os-text b) 0 0 0))) (if (%lt r 0) r (%get64 b at)))))
(os-put
  (fn (fd t at)
    (let ((left (%sub (%byte-len t) at)))
      (if (%eq left 0)
        0
        (let ((n (%syscall SYS-WRITE fd (%add (os-text t) at) left 0 0)))
          (if (%lt 0 n) (os-put fd t (%add at n)) (if (%eq n -4) (os-put fd t at) n)))))))
(os.sys-out (fn (fd x) (let ((r (os-put (if (%eq fd 2) 2 1) (os-real x) 0))) 0)))
(os.sys-write
  (fn (p x)
    (let ((fd (os-file p TO-WRITE)))
      (if (%lt fd 0)
        (os-error fd)
        (let ((r (os-put fd (os-real x) 0)) (c (os-close fd))) (if (%lt r 0) (os-error r) 0))))))
(OS-ERRORS
  (quote ((1 . "Operation not permitted")
          (2 . "No such file or directory")
          (13 . "Permission denied")
          (17 . "File exists")
          (20 . "Not a directory")
          (21 . "Is a directory")
          (24 . "Too many open files")
          (28 . "No space left on device")
          (30 . "Read-only file system")
          (36 . "File name too long"))))
(os-reason
  (fn (n xs)
    (if (%null? xs)
      (quote "Input/output error")
      (if (%eq (%car (%car xs)) n) (%cdr (%car xs)) (os-reason n (%cdr xs))))))
(os-error
  (fn (r)
    (let ((n (%sub 0 r)))
      (os.symbytes
        (%cons (os-reason n OS-ERRORS) (%cons (quote " (os error ") (%cons (os.sys-text@int n) (quote (")")))))))))
(os-ok (fn (r) (%lt -1 r)))
(os.sys-clock
  (fn ()
    (let ((b (os.bytes-new 16)))
      (if (%eq TARGET-OS OS-MAC)
        (let ((r (%syscall SYS-CLOCK (os-text b) 0 0 0 0))) (%add (%mul (%get64 b 0) 1000) (%div (%get32 b 8) 1000)))
        (let ((r (%syscall SYS-CLOCK 0 (os-text b) 0 0 0)))
          (%add (%mul (%get64 b 0) 1000) (%div (%get64 b 8) 1000000)))))))
(os-c-len (fn (p n) (if (%eq (%read 1 (%add p n)) 0) n (os-c-len p (%add n 1)))))
(os-c-text (fn (p) (let ((n (os-c-len p 0)) (b (os.bytes-new n)) (w (os-words p (os-text b) (%add p n)))) b)))
(os-c-text-z
  (fn (p) (let ((n (os-c-len p 0)) (b (os.bytes-new (%add n 1))) (w (os-words p (os-text b) (%add p n)))) b)))
(os-same-mem
  (fn (a b i ln)
    (if (%lt i ln) (if (%eq (%read 1 (%add a i)) (%read 1 (%add b i))) (os-same-mem a b (%add i 1) ln) 0) 1)))
(os-env-arr
  (fn ()
    (let ((f (os-c-named (quote "_NSGetEnviron"))))
      (if (%lt 0 f) (let ((pp (os-c f (quote ())))) (if (%eq pp 0) 0 (%word pp))) 0))))
(os-env-next
  (fn (arr i)
    (let ((p (%word (%add arr (%shl i 3)))))
      (if (%eq p 0) (quote ()) (%cons (os-c-text p) (os-env-next arr (%add i 1)))))))
(os-env-z
  (fn (arr i)
    (let ((p (%word (%add arr (%shl i 3)))))
      (if (%eq p 0) (quote ()) (%cons (os-c-text-z p) (os-env-z arr (%add i 1)))))))
(os-env-var
  (fn (arr i x ln)
    (let ((p (%word (%add arr (%shl i 3)))))
      (if (%eq p 0)
        (quote ())
        (let ((n (os-c-len p 0)))
          (if (if (%le ln n) (os-same-mem p (os-text x) 0 ln) 0)
            (let ((out (%sub n ln)) (b (os.bytes-new out)) (w (os-words (%add p ln) (os-text b) (%add p n)))) b)
            (os-env-var arr (%add i 1) x ln)))))))
(os-slices
  (fn (all at)
    (if (%lt at (%byte-len all))
      (let ((e (os.find all (quote-zero) at)) (end (if (%lt e 0) (%byte-len all) e)))
        (let ((rest (os-slices all (%add end 1)))) (if (%lt at end) (%cons (%slice all at end) rest) rest)))
      (quote ()))))
(os-env-list
  (fn ()
    (if (%eq TARGET-OS OS-MAC)
      (let ((arr (os-env-arr))) (if (%eq arr 0) (quote ()) (os-env-next arr 0)))
      (let ((all (os.sys-read (quote "/proc/self/environ")))) (if (%null? all) (quote ()) (os-slices all 0))))))
(os-self-path
  (fn ()
    (if (%eq TARGET-OS OS-MAC)
      (let ((f (os-c-named (quote "_NSGetExecutablePath"))))
        (if (%lt 0 f)
          (let ((b (%blank 4096))
                (sz (os.bytes-new 8))
                (w (%put32 sz 0 4096))
                (r (os-c f (os-ready (%cons b (%cons sz (quote ())))))))
            (if (%eq r 0) (let ((e (os.find b (quote-zero) 0))) (if (%lt e 0) b (%slice b 0 e))) (quote "")))
          (quote "")))
      (let ((b (%blank 4096))
            (n (%syscall SYS-READLINK HERE (os-text (quote "/proc/self/exe\x00")) (os-text b) 4095 0)))
        (if (if (%lt n 8) 1 (%eq? (%slice b 0 7) (quote "/memfd:"))) (quote "/proc/self/exe") (%slice b 0 n))))))
(os-cwd
  (fn ()
    (let ((b (%blank 4096)))
      (if (%eq TARGET-OS OS-MAC)
        (let ((fd (%syscall SYS-OPEN HERE (os-text (quote ".\x00")) TO-READ 0 0)))
          (if (%lt fd 0)
            (quote "")
            (let ((r (%syscall 92 fd 50 (os-text b) 0 0)) (c (os-close fd)))
              (if (%lt r 0) (quote "") (let ((e (os.find b (quote-zero) 0))) (if (%lt e 0) b (%slice b 0 e)))))))
        (let ((n (%syscall SYS-GETCWD (os-text b) 4096 0 0 0))) (if (%lt n 2) (quote "") (%slice b 0 (%sub n 1))))))))
(os.sys-env
  (fn (x)
    (let ((k (os.symbytes (%cons (os-real x) (quote ("="))))))
      (if (%eq TARGET-OS OS-MAC)
        (let ((arr (os-env-arr))) (if (%eq arr 0) (quote ()) (os-env-var arr 0 k (%byte-len k))))
        (let ((all (os.sys-read (quote "/proc/self/environ")))) (if (%null? all) all (os-var all k 0)))))))
(os-var
  (fn (all x at)
    (if (%lt at (%byte-len all))
      (let ((e (os.find all (quote-zero) at)) (end (if (%lt e 0) (%byte-len all) e)) (from (%add at (%byte-len x))))
        (if (if (%le from end) (os-same all at x 0 (%byte-len x)) 0) (%slice all from end) (os-var all x (%add end 1))))
      (quote ()))))
(quote-zero (fn () (os.bytes-new 1)))
(os-count (fn (xs n) (if (%null? xs) n (os-count (%cdr xs) (%add n 1)))))
(os.madvise
  (fn (a n how)
    (if (%eq TARGET-OS OS-MAC)
      (if (%eq how ADVISE-GIVE)
        (let ((page (os-paged a)) (end (%and (%add a n) (%sub 0 OS-PAGE))))
          (if (%lt page end) (let ((r (os-map page (%sub end page) 3))) 0) 0))
        0)
      (let ((r (%syscall SYS-MADVISE a n how 0 0))) 0))))
;; Of the N pages from A: 1 in the word at TO + 8i when page i is no longer the image's own, by Linux's page map, and
;; for every page without one.
(os.written
  (fn (a n to)
    ;; the collector asks this, so nothing here takes memory, not even a box for a number that a function gives
    (if (%eq TARGET-OS OS-MAC)
      (let ((r (%syscall 78 a (%shl n PAGE-SHIFT) to 0 0))) (os-pages-mac to n (%eq r 0)))
      (let ((path (quote "/proc/self/pagemap\x00"))
            (fd (%syscall SYS-OPEN HERE (os-text path) TO-READ 0 0))
            (size (%shl n 3))
            (r (if (%lt fd 0) 0 (%syscall SYS-PREAD fd to size (%shl (%shr a PAGE-SHIFT) 3) 0)))
            (c (if (%lt fd 0) #f (%eq (%syscall SYS-SHUT fd 0 0 0 0) 0))))
        (os-pages to (%add to size) (%eq r size))))))
(os-pages-mac
  (fn (to i ok)
    (if (%lt 0 i)
      (let ((j (%sub i 1))
            (b (if ok (%read 1 (%add to j)) 193))
            (own (if ok (%eq (%and b 224) 0) 0))
            (w (%poke (%add to (%shl j 3)) (%block-at 0 (if own 0 1)))))
        (os-pages-mac to j ok))
      0)))
(os-pages
  (fn (p e read)
    (if (%lt p e)
      (let ((top (%read 1 (%add p 7)))
            (own (if read (if (%eq (%and top 32) 0) (%eq (%and top 192) 0) 1) 0))
            (w (%poke p (%block-at 0 (if own 0 1)))))
        (os-pages (%add p WORD-BYTES) e read))
      0)))
;; What the kernel takes: an int, the bytes of a string, (STR . OFFSET) into them, or a list as an array of words that
;; ends in 0. All memory is made before an address is taken.
(os.sys-call
  (fn (no xs)
    (if (%lt no 0)
      (if (%eq no -2) (os-started (%car xs) (%car (%cdr xs))) (if (%eq no -1) (os-c-named (%car xs)) 0))
      (if (%lt C-FROM no) (os-c no (os-ready xs)) (os.sys-call@os no xs)))))
(os.sys-call@os
  (fn (no xs)
    (let ((ys (os-ready xs)) (y2 (os-next ys)) (y3 (os-next y2)) (y4 (os-next y3)) (y5 (os-next y4)) (y6 (os-next y5)))
      (if (%null? y6)
        (%syscall no (os-arg ys) (os-arg y2) (os-arg y3) (os-arg y4) (os-arg y5))
        (let ((s (%poke (gc-at S-SIXTH) (%block-at 0 (os-arg y6))))
              (r (%syscall no (os-arg ys) (os-arg y2) (os-arg y3) (os-arg y4) (os-arg y5)))
              (z (%poke (gc-at S-SIXTH) (%block-at 0 0))))
          r)))))
(os-next (fn (xs) (if (%null? xs) xs (%cdr xs))))
(os-arg (fn (xs) (if (%null? xs) 0 (os-raw (%car xs)))))
(os-part? (fn (x) (if (%eq? (%kind x) (quote list)) (%eq? (%kind (%cdr x)) (quote int)) 0)))
(os-raw
  (fn (x)
    (if (%eq? (%kind x) (quote int))
      x
      (if (%eq? (%kind x) (quote list))
        (if (os-part? x) (%add (os-raw (%car x)) (%cdr x)) (os-text (os-addressed x)))
        (os-text x)))))
(os-ready
  (fn (xs)
    (if (%null? xs)
      xs
      (let ((x (%car xs))
            (y (if (%eq? (%kind x) (quote list)) (if (os-part? x) x (os-array x)) (if (%null? x) (os.bytes-new 8) x))))
        (%cons y (os-ready (%cdr xs)))))))
;; An array is its room and what goes there. The addresses are written once all memory is made: a collection sees no use
;; of a text in them.
(os-array (fn (xs) (let ((t (os.bytes-new (%shl (%add (os-count xs 0) 1) 3)))) (%cons t (os-ready xs)))))
(os-addressed (fn (a) (os-row (%cdr a) (%car a) 0)))
(os-row (fn (xs t i) (if (%null? xs) t (let ((w (%put64 t i (os-raw (%car xs))))) (os-row (%cdr xs) t (%add i 8))))))
;; C. This program has no C library. The first time a name is asked for, the system's own loader is mapped and started
;; as the system starts it, on a stack of its own
;; and with a program of two parts: it needs the C library, and it wants the address of dlsym in the word C-SLOT. Then
;; the loader goes on in kq_c_back, and any library opens by dlopen.
(C-ROOM 16777216)
(C-TOP 8388608)
(C-DYNAMIC 256)
(C-SYMBOLS 512)
(C-WANTED 640)
(C-SLOT 704)
(C-TEXTS 768)
(C-NAME 1024)
(C-PATH 1088)
(C-AUX 2048)
(C-ENV 16384)
(C-ENV-MOST 4194304)
(os-try-loader
  (fn (xs)
    (if (%null? xs)
      (quote ())
      (let ((p (%car xs)) (fd (os-file p TO-READ))) (if (%lt fd 0) (os-try-loader (%cdr xs)) (%cons fd p))))))
(os-open-loader
  (fn ()
    (if (%eq TARGET-OS OS-MAC)
      (quote ())
      (os-try-loader
        (if (%eq TARGET-ARCH ARCH-ARM64)
          (quote ("/lib/ld-linux-aarch64.so.1" "/lib64/ld-linux-aarch64.so.1" "/lib/ld-musl-aarch64.so.1"))
          (quote ("/lib64/ld-linux-x86-64.so.2" "/lib/ld-linux-x86-64.so.2" "/lib/ld-musl-x86_64.so.1")))))))
(os-c-named
  (fn (name)
    (let ((at (if (%eq (gc-st S-C) 0) (os-c-start) (gc-st S-C))))
      (if (%lt 0 at) (os-c at (os-ready (%cons (if (%eq TARGET-OS OS-MAC) -2 0) (%cons name (quote ()))))) 0))))
;; What the call takes is held until it is over: a callback may collect.
(os-c
  (fn (at ys)
    (let ((t (os.bytes-new 80))
          (w (os-c-words t ys 0))
          (r (%c-call at (os-text t)))
          (z (%poke (gc-at S-SECOND) (%cons t ys))))
      r)))
(os-c-words
  (fn (t ys i)
    (if (if (%null? ys) 1 (%eq i 80))
      t
      (let ((w (%put64 t i (os-raw (%car ys))))) (os-c-words t (%cdr ys) (%add i 8))))))
(os-word! (fn (at n) (%poke at (%block-at 0 n))))
(os-two! (fn (at a b) (let ((x (os-word! at a)) (y (os-word! (%add at 8) b))) (%add at 16))))
(os-part!
  (fn (at how from size)
    (let ((a (os-two! at how 0)) (b (os-two! a from from)) (c (os-two! b size size)) (d (os-word! c 8))) (%add c 8))))
(os-text! (fn (at t) (os-words (os-text t) at (%add (os-text t) (%byte-len t)))))
(os-loaded
  (fn (fd head i n base)
    (if (%eq i n)
      base
      (let ((p (%add (%get64 head 32) (%mul 56 i)))
            (how (%shr (%get64 head p) 32))
            (at (%get64 head (%add p 16)))
            (low (%and at (%sub PAGE-SIZE 1)))
            (size (%get64 head (%add p 32)))
            (prot (%or (%and (%shr how 2) 1) (%or (%and how 2) (%shl (%and how 1) 2))))
            (m
              (if (%eq (%get32 head p) 1)
                (os-map-file (%add base (%sub at low)) (%add size low) prot 18 fd (%sub (%get64 head (%add p 8)) low))
                0))
            (z
              (if (%eq m 0)
                0
                (if (%lt size (%get64 head (%add p 40)))
                  (os-blanked (%add base (%add at size)) (%add m (os-paged (%add size low))))
                  0))))
        (os-loaded fd head (%add i 1) n base)))))
(os-blanked (fn (p e) (if (%lt p e) (let ((w (%write 1 p 0))) (os-blanked (%add p 1) e)) 0)))
(os-span
  (fn (head i n most)
    (if (%eq i n)
      most
      (let ((p (%add (%get64 head 32) (%mul 56 i)))
            (e (if (%eq (%get32 head p) 1) (%add (%get64 head (%add p 16)) (%get64 head (%add p 40))) 0)))
        (os-span head (%add i 1) n (if (%lt most e) e most))))))
(os-read-in (fn (path at e) (let ((fd (os-file path TO-READ)) (end (os-read-on fd at e)) (z (os-close fd))) end)))
(os-read-on
  (fn (fd at e)
    (let ((n (if (%lt at e) (%syscall SYS-READ fd at (%sub e at) 0 0) 0)))
      (if (%lt 0 n) (os-read-on fd (%add at n) e) at))))
;; The words of the first stack: where each variable of the environment starts, and then what the system says of this
;; process, with the loader and its program in place of ours.
(os-vars!
  (fn (to at e fresh)
    (if (%lt at e)
      (os-vars! (if fresh (let ((w (os-word! to at))) (%add to 8)) to) (%add at 1) e (%eq (%read 1 at) 0))
      (let ((w (os-word! to 0))) (%add to 8)))))
(os-aux!
  (fn (to at m base)
    (let ((k (%word at))
          (v (%word (%add at 8)))
          (n (os-two! to k (if (%eq k 3) m (if (%eq k 5) 4 (if (%eq k 7) base (if (%eq k 9) (%c-back) v)))))))
      (if (%eq k 0) n (os-aux! n (%add at 16) m base)))))
(os-c-start
  (fn ()
    (if (%eq TARGET-OS OS-MAC)
      0
      (let ((got (os-open-loader)))
        (if (%null? got)
          0
          (let ((fd (%car got))
                (lpath (%cdr got))
                (musl (%le 0 (os.find lpath (quote "musl") 0)))
                (head (os-part-of fd 0 4096))
                (n (%and (%shr (%get64 head 56) 0) 65535))
                (base (os-map 0 (os-paged (os-span head 0 n 0)) 3))
                (l (os-loaded fd head 0 n base))
                (z (os-close fd))
                (m (os-map 0 C-ROOM 3))
                (top (%add m C-TOP))
                (dyn (%add m C-DYNAMIC))
                (texts (%add m C-TEXTS))
                (name (%add m C-NAME))
                (p1 (os-part! m 25769803777 m C-ROOM))
                (p2 (os-part! p1 25769803778 dyn (if musl 144 176)))
                (p3 (os-part! p2 27455186257 0 0))
                (path (%add m C-PATH))
                (pt (os-text! path (os-path lpath)))
                (p4 (os-part! p3 17179869187 path (%add (%byte-len lpath) 1)))
                (t
                  (os-text! texts
                    (os.symbytes
                      (if musl
                        (quote (0 "libc.so" 0 "dlsym" 0 0 0 0))
                        (quote (0 "libc.so.6" 0 "libdl.so.2" 0 "libpthread.so.0" 0 "dlsym" 0 0 0 0))))))
                (d1 (os-two! dyn 1 1))
                (d2 (if musl d1 (os-two! d1 1 11)))
                (d3 (if musl d2 (os-two! d2 1 22)))
                (d4 (os-two! d3 5 texts))
                (d5 (os-two! d4 6 (%add m C-SYMBOLS)))
                (d6 (os-two! d5 10 (if musl 18 48)))
                (d7 (os-two! d6 11 24))
                (d8 (os-two! d7 7 (%add m C-WANTED)))
                (d9 (os-two! d8 8 24))
                (d10 (os-two! d9 9 24))
                (s (os-word! (%add m (%add C-SYMBOLS 24)) (if musl 77309411337 77309411366)))
                (r
                  (os-two! (%add m C-WANTED) (%add m C-SLOT)
                    (%or (%shl 1 32) (if (%eq TARGET-ARCH ARCH-ARM64) 1025 6))))
                (nm (os-text! name (os.symbytes (quote ("quench" 0 0)))))
                (env (%add m C-ENV))
                (ee (os-read-in (quote "/proc/self/environ") env (%add env C-ENV-MOST)))
                (aux (%add m C-AUX))
                (ae (os-read-in (quote "/proc/self/auxv") aux (%add m C-ENV)))
                (a1 (os-two! top 1 name))
                (a2 (os-word! a1 0))
                (vars (os-vars! (%add a1 8) env ee 1))
                (a3 (os-aux! vars aux m base))
                (e (os-word! (%sub top 8) (%add base (%get64 head 24))))
                (go (%seg-switch (%add name 8) (%sub top 56) (quote ())))
                (at (%word (%add m C-SLOT)))
                (k (gc-set S-C (%block-at 0 at))))
            at))))))
;; Numbers. A float is taken apart as its bits: 52 of fraction, 11 of exponent, the sign.
(OS-FRACTION 4503599627370495)
(OS-ONE 4503599627370496)
(OS-MAG 9223372036854775807)
(OS-LOW 4294967295)
(os.clock
  (fn ()
    (if (%eq TARGET-OS OS-MAC)
      (let ((b (os.bytes-new 144)) (r (%syscall 117 0 (os-text b) 0 0 0)))
        (%fadd (%i2f (%add (%get64 b 0) (%get64 b 16))) (%fdiv (%i2f (%add (%get32 b 8) (%get32 b 24))) 1e6)))
      (let ((b (os.bytes-new 16)) (r (%syscall SYS-CLOCK 3 (os-text b) 0 0 0)))
        (%fadd (%i2f (%get64 b 0)) (%fdiv (%i2f (%get64 b 8)) 1e9))))))
;; The rest of X / Y is exact. Whole numbers that fit an int go by its division, others bit by bit, ten at a time.
(os.frem
  (fn (x y)
    (let ((i (%f2i x)) (j (%f2i y)))
      (if (if (%feq (%i2f i) x) (if (%feq (%i2f j) y) (if (%eq j 0) 0 (if (%lt i OS-MAG) (%lt j OS-MAG) 0)) 0) 0)
        (let ((r (if (%eq j -1) 0 (%rem i j)))) (if (%eq r 0) (%fmul x 0.0) (%i2f r)))
        (os-frem x y)))))
(OS-INF 9218868437227405312)
;; A whole float is handed on and not its bits: an int of 64 bits would need a box between two functions.
(os-frem
  (fn (x y)
    (let ((a (%and (%fbits x) OS-MAG)) (b (%and (%fbits y) OS-MAG)))
      (if (if (%eq b 0) 1 (if (%lt a OS-INF) (%lt OS-INF b) 1))
        (%fdiv (%fmul x y) (%fmul x y))
        (if (%lt a b)
          x
          (let ((ea (%shr a 52))
                (eb (%shr b 52))
                (r (os-rem-down (os-part x) (os-part y) (%sub (os-least ea) (os-least eb))))
                (z (os-by-two r (os-least eb))))
            (if (%lt (%fbits x) 0) (%fmul z -1.0) z)))))))
(os-part
  (fn (x)
    (let ((a (%and (%fbits x) OS-MAG)) (e (%shr a 52))) (%i2f (if (%eq e 0) a (%or (%and a OS-FRACTION) OS-ONE))))))
(os-least (fn (e) (if (%eq e 0) 1 e)))
(os-whole (fn (a e) (if (%eq e 0) a (%or (%and a OS-FRACTION) OS-ONE))))
(os-rem-down
  (fn (a b n)
    (if (%lt 10 n)
      (os-rem-down (%i2f (%shl (%rem (%f2i a) (%f2i b)) 10)) b (%sub n 10))
      (%i2f (%rem (%shl (%rem (%f2i a) (%f2i b)) n) (%f2i b))))))
;; F times the power of two that a float with the exponent E counts in.
(os-by-two (fn (f e) (%fmul f (if (%lt 52 e) (%bitsf (%shl (%sub e 52) 52)) (%bitsf (%shl 1 (%sub e 1)))))))
;; The power is worked out in two parts, as FreeBSD's e_pow.c does it and V8 after it.
(OS-HI-ONLY -4294967296)
(os-hi (fn (x) (%shr (%fbits x) 32)))
(os-front (fn (x) (%bitsf (%and (%fbits x) OS-HI-ONLY))))
(os-hi-set (fn (x hi) (%bitsf (%or (%shl hi 32) (%and (%fbits x) OS-LOW)))))
(os.fpow
  (fn (x y)
    (if (if (%feq y 0.0) 1 (%feq x 1.0))
      1.0
      (if (if (%feq x x) (if (%feq y y) 0 1) 1)
        (%fadd x y)
        (let ((bx (%fbits x)) (by (%fbits y)) (ax (%and bx OS-MAG)) (ay (%and by OS-MAG)) (odd (os-odd y)))
          (if (%eq ay OS-INF)
            (if (%eq ax 4607182418800017408)
              1.0
              (if (%eq (if (%lt 4607182418800017408 ax) 1 0) (if (%lt 0 by) 1 0)) (%bitsf OS-INF) 0.0))
            (if (%feq y 1.0)
              x
              (if (%feq y -1.0)
                (%fdiv 1.0 x)
                (if (%feq y 2.0)
                  (%fmul x x)
                  (if (if (%feq y 0.5) (%lt -1 bx) 0)
                    (%fsqrt x)
                    (if (if (%eq ax 0) 1 (if (%eq ax OS-INF) 1 (%feq x -1.0)))
                      (let ((z (if (%lt by 0) (%fdiv 1.0 (%bitsf ax)) (%bitsf ax))))
                        (if (%lt bx 0)
                          (if (%eq odd 1) (%fmul z -1.0) (if (%feq x -1.0) (if (%eq odd 0) (%fdiv 0.0 0.0) z) z))
                          z))
                      (if (if (%lt bx 0) (%eq odd 0) 0)
                        (%fdiv 0.0 0.0)
                        (os-pow-of (%bitsf ax) y (%shr ax 32) (%shr ay 32)
                          (if (if (%lt bx 0) (%eq odd 1) 0) -1.0 1.0))))))))))))))
;; 1 for an odd whole number, 2 for an even one, 0 for the others.
(os-odd
  (fn (y)
    (let ((ay (%and (%fbits y) OS-MAG)) (e (%sub (%shr ay 52) 1023)))
      (if (%lt 52 e)
        2
        (if (%lt e 0)
          0
          (let ((m (%or (%and ay OS-FRACTION) OS-ONE)) (s (%sub 52 e)) (j (%shr m s)))
            (if (%eq (%shl j s) m) (%sub 2 (%and j 1)) 0)))))))
(os-pow-of
  (fn (x y ix iy sg)
    (if (%lt 1105199104 iy)
      (if (if (%lt 1139802112 iy) 1 (if (%lt ix 1072693247) 1 (%lt 1072693248 ix)))
        (if (%lt ix 1072693248)
          (if (%flt y 0.0) (%fmul sg (%bitsf OS-INF)) (%fmul sg 0.0))
          (if (%flt y 0.0) (%fmul sg 0.0) (%fmul sg (%bitsf OS-INF))))
        (let ((t (%fsub x 1.0))
              (w (%fmul (%fmul t t) (%fsub 0.5 (%fmul t (%fsub 0.3333333333333333 (%fmul t 0.25))))))
              (u (%fmul 1.4426950216293335 t))
              (v (%fsub (%fmul t 1.9259629911266175e-8) (%fmul w 1.4426950408889634)))
              (t1 (os-front (%fadd u v))))
          (os-pow-end sg y t1 (%fsub v (%fsub t1 u)))))
      (let ((low (%lt ix 1048576))
            (a1 (if low (%fmul x 9007199254740992.0) x))
            (i1 (if low (os-hi a1) ix))
            (j (%and i1 1048575))
            (up (%lt 767609 j))
            (k (if (%lt 235662 j) (if up 0 1) 0))
            (n (%add (%sub (%add (%shr i1 20) (if up 1 0)) 1023) (if low -53 0)))
            (ik (%sub (%or j 1072693248) (if up 1048576 0)))
            (ax (os-hi-set a1 ik))
            (bp (if (%eq k 0) 1.0 1.5))
            (dh (if (%eq k 0) 0.0 0.5849624872207642))
            (dl (if (%eq k 0) 0.0 1.350039202129749e-8))
            (u (%fsub ax bp))
            (v (%fdiv 1.0 (%fadd ax bp)))
            (ss (%fmul u v))
            (sh (os-front ss))
            (th (%bitsf (%shl (%add (%add (%or (%shr ik 1) 536870912) 524288) (%shl k 18)) 32)))
            (tl (%fsub ax (%fsub th bp)))
            (sl (%fmul v (%fsub (%fsub u (%fmul sh th)) (%fmul sh tl))))
            (s2 (%fmul ss ss))
            (p
              (%fadd 0.5999999999999946
                (%fmul s2
                  (%fadd 0.4285714285785502
                    (%fmul s2
                      (%fadd 0.33333332981837743
                        (%fmul s2
                          (%fadd 0.272728123808534
                            (%fmul s2 (%fadd 0.23066074577556175 (%fmul s2 0.20697501780033842)))))))))))
            (r (%fadd (%fmul (%fmul s2 s2) p) (%fmul sl (%fadd sh ss))))
            (h2 (%fmul sh sh))
            (t2 (os-front (%fadd (%fadd 3.0 h2) r)))
            (l2 (%fsub r (%fsub (%fsub t2 3.0) h2)))
            (uu (%fmul sh t2))
            (vv (%fadd (%fmul sl t2) (%fmul l2 ss)))
            (ph (os-front (%fadd uu vv)))
            (pl (%fsub vv (%fsub ph uu)))
            (zh (%fmul 0.9617967009544373 ph))
            (zl (%fadd (%fadd (%fmul -7.028461650952758e-9 ph) (%fmul pl 0.9617966939259756)) dl))
            (t (%i2f n))
            (t1 (os-front (%fadd (%fadd (%fadd zh zl) dh) t))))
        (os-pow-end sg y t1 (%fsub zl (%fsub (%fsub (%fsub t1 t) dh) zh)))))))
(os-pow-end
  (fn (sg y t1 t2)
    (let ((y1 (os-front y)) (pl (%fadd (%fmul (%fsub y y1) t1) (%fmul y t2))) (ph (%fmul y1 t1)) (z (%fadd pl ph)))
      (if (%fle 1024.0 z)
        (if (if (%feq z 1024.0) (%fle (%fadd pl 8.008566259537294e-17) (%fsub z ph)) 0)
          (os-pow-two sg pl ph z)
          (%fmul sg (%bitsf OS-INF)))
        (if (%fle z -1075.0)
          (if (if (%feq z -1075.0) (%flt (%fsub z ph) pl) 0) (os-pow-two sg pl ph z) (%fmul sg 0.0))
          (os-pow-two sg pl ph z))))))
(os-pow-two
  (fn (sg pl p0 z0)
    (let ((n (if (%flt (%fmul z0 z0) 0.25) 0 (%f2i (if (%flt z0 0.0) (%fsub z0 0.5) (%fadd z0 0.5)))))
          (ph (%fsub p0 (%i2f n)))
          (t (os-front (%fadd pl ph)))
          (u (%fmul t 0.6931471824645996))
          (v (%fadd (%fmul (%fsub pl (%fsub t ph)) 0.6931471805599453) (%fmul t -1.904654299957768e-9)))
          (z (%fadd u v))
          (w (%fsub v (%fsub z u)))
          (tz (%fmul z z))
          (t1
            (%fsub z
              (%fmul tz
                (%fadd 0.16666666666666602
                  (%fmul tz
                    (%fadd -0.0027777777777015593
                      (%fmul tz
                        (%fadd 6.613756321437934e-5
                          (%fmul tz (%fadd -1.6533902205465252e-6 (%fmul tz 4.1381367970572385e-8)))))))))))
          (r (%fsub (%fdiv (%fmul z t1) (%fsub t1 2.0)) (%fadd w (%fmul z w))))
          (e (%fsub 1.0 (%fsub r z)))
          (b (%add (%fbits e) (%shl n 52))))
      (%fmul sg
        (if (%lt 0 (%add (%shr (%fbits e) 52) n))
          (%bitsf b)
          (%fmul (%fmul e (%bitsf (%shl (%add (%add n 1023) 200) 52))) 6.223015277861142e-61))))))
;; 10^(28j) for j from -13 on: the first 189 bits, in words of 63. Every power of ten that a float can need, 10^-348 to
;; 10^325, comes out of them right to its 126th bit.
(OS-TENS
  (quote ((8131197027081561782 6955289565823793928 3407089856432110601)
          (8210410812561869915 9171236256737502921 2794311931334342780)
          (8290396295467442927 6624312511386848495 3871668863554237306)
          (8371160993642713444 8389308921011453914 2243389918904870370)
          (8452712498170643941 5879314530452927159 90526112279962597)
          (8535058474086213470 7583551416783411466 630844296325708102)
          (8618206661096855154 2431629734760816397 1407155235864519921)
          (8702164874309912144 8579702197267850928 4540163624171608390)
          (8786941004967180435 1630996757909074750 6565569517843895186)
          (8872543021186607550 6003727033359828405 3837394552741336235)
          (8958978968711216842 2119246097312621642 5078253710495250153)
          (9046256971665327767 4302548137625868740 6162553640941738625)
          (9134385233318143238 7129945171615159551 1070615088080732660)
          (4611686018427387904 0 0)
          (4656612873077392578 1152921504606846976 0)
          (4701977403289150031 8069953843416418409 288230376151711744)
          (4747783872879899373 6794130776295110718 4687185624025414026)
          (4794036587204811087 70003547160262508 1050743752455299602)
          (4840739893561647841 207879048575150700 5443949364282093950)
          (4887898181599367491 2611754858345611792 6873110927781327930)
          (4935515883730706673 1227225645436504000 7088189253850497537)
          (4983597475548783767 6966887050417449627 8611472619154517905)
          (5032147476247760397 483048914547496227 4951979441460399558)
          (5081170449047600985 3945947253462071418 1141881197197006464)
          (5130671001622970311 6179996945776024978 805083760262010640))))
(os-high
  (fn (a b)
    (let ((ah (%shr a 32))
          (al (%and a OS-LOW))
          (bh (%shr b 32))
          (bl (%and b OS-LOW))
          (m (%add (%mul al bh) (%and (%shr (%mul al bl) 32) OS-LOW)))
          (n (%add (%mul ah bl) (%and m OS-LOW))))
      (%add (%add (%mul ah bh) (%shr m 32)) (%shr n 32)))))
(os-over (fn (a b) (%or (%shl (os-high a b) 1) (if (%lt (%mul a b) 0) 1 0))))
(os-top (fn (x) (if (%lt x 4611686018427387904) (os-top (%shl x 1)) x)))
(os-five (fn (i p) (if (%lt 0 i) (os-five (%sub i 1) (%mul p 5)) p)))
(os-carry (fn (x) (if (%lt x 0) 1 0)))
;; The first 126 bits of 10^E, as two words of 63.
(os-ten
  (fn (e)
    (let ((j (%shr (%mul (%add e 364) 613566757) 34)))
      (os-ten-in OS-TENS j (os-top (os-five (%sub (%add e 364) (%mul 28 j)) 1))))))
(os-ten-in
  (fn (rows j f)
    (if (%null? rows) (%cons 0 0) (if (%lt 0 j) (os-ten-in (%cdr rows) (%sub j 1) f) (os-ten-by (%car rows) f)))))
(os-ten-by
  (fn (row f)
    (let ((q2 (%car row))
          (q1 (%car (%cdr row)))
          (q0 (%car (%cdr (%cdr row))))
          (m0 (%add (%and (%mul q1 f) OS-MAG) (os-over q0 f)))
          (m1 (%add (%add (%and (%mul q2 f) OS-MAG) (os-carry m0)) (os-over q1 f)))
          (m2 (%add (os-over q2 f) (os-carry m1)))
          (a (%and m1 OS-MAG)))
      (if (%lt m2 4611686018427387904)
        (%cons (%or (%shl m2 1) (%shr a 62)) (%or (%and (%shl a 1) OS-MAG) (%and (%shr m0 62) 1)))
        (%cons m2 a)))))
;; A float as its shortest decimal, the nearest one of them: 1.5e-7. Up to 15 digits are found by one product and proven
;; by one quotient; the others as Giulietti's Schubfach finds them.
(os.f2sym
  (fn (x)
    (if (%feq x x)
      (let ((b (%fbits x)) (a (%and b OS-MAG)) (sign (if (%lt b 0) (quote "-") (quote ""))))
        (if (%eq a 0)
          (%symcat sign (quote "0e0"))
          (if (%eq a OS-INF) (%symcat sign (quote "inf")) (%symcat sign (os-short (%bitsf a) a)))))
      (quote "NaN"))))
(os-short
  (fn (x a)
    (let ((k (%sub 14 (%shr (%mul (%sub (%shr a 52) 1023) 1292913986) 32)))
          (n
            (if (if (%lt -8 k) (%lt k 23) 0)
              (if (%lt k 0) (os-near (%fdiv x (os-ten-float (%sub 0 k)))) (os-near (%fmul x (os-ten-float k))))
              0)))
      (if
        (if (%lt 0 n)
          (if (%lt n 1000000000000000)
            (%feq (if (%lt k 0) (%fmul (%i2f n) (os-ten-float (%sub 0 k))) (%fdiv (%i2f n) (os-ten-float k))) x)
            0)
          0)
        (os-sci n (%sub 0 k))
        (os-schub (os-whole a (%shr a 52)) (%sub (os-least (%shr a 52)) 1075) (%shr a 52))))))
(os-near (fn (x) (%f2i (%fadd x 0.5))))
(os-ten-float (fn (k) (if (%lt k 16) (%i2f (os-ten-int k 1)) (%fmul (%i2f (os-ten-int (%sub k 15) 1)) 1e15))))
(os-ten-int (fn (k n) (if (%lt 0 k) (os-ten-int (%sub k 1) (%mul n 10)) n)))
(os-sci
  (fn (n e)
    (if (%eq (%rem n 10) 0)
      (os-sci (%div n 10) (%add e 1))
      (let ((t (os.sys-text@int n)) (l (%byte-len t)) (p (os.sys-text@int (%add e (%sub l 1)))))
        (if (%eq l 1)
          (%symcat t (%symcat (quote "e") p))
          (os.symbytes
            (%cons (%slice t 0 1)
              (%cons (quote ".") (%cons (%slice t 1 l) (%cons (quote "e") (%cons p (quote ()))))))))))))
(os-odd-part
  (fn (g1 g0 c)
    (let ((z (%add (%and (%shr (%mul g1 c) 1) OS-MAG) (os-high g0 c))))
      (%or (%add (os-high g1 c) (os-carry z)) (if (%eq (%and z OS-MAG) 0) 0 1)))))
(os-schub
  (fn (c q e)
    (let ((edge (if (%eq c OS-ONE) (%lt 1 e) 0))
          (out (%and c 1))
          (k (%shr (%sub (%mul q 661971961083) (if edge 274743187321 0)) 41))
          (h (%add (%add q (%shr (%mul (%sub 0 k) 913124641741) 38)) 2))
          (g (os-ten (%sub 0 k)))
          (g1 (%car g))
          (g0 (%add (%cdr g) 1))
          (cb (%shl c 2))
          (vb (os-odd-part g1 g0 (%shl cb h)))
          (vl (%add (os-odd-part g1 g0 (%shl (%sub cb (if edge 1 2)) h)) out))
          (vr (%sub (os-odd-part g1 g0 (%shl (%add cb 2) h)) out))
          (s (%shr vb 2))
          (sp (%mul 10 (%div s 10)))
          (tp (%add sp 10))
          (ui (%le vl (%shl sp 2)))
          (wi (%le (%shl tp 2) vr)))
      (if (if (%lt 9 s) (if ui (if wi 0 1) wi) 0)
        (os-sci (if ui sp tp) k)
        (let ((t (%add s 1)) (u (%le vl (%shl s 2))) (w (%le (%shl t 2) vr)) (d (%sub vb (%shl (%add s t) 1))))
          (os-sci (if (if u (if w 0 1) w) (if u s t) (if (if (%lt d 0) 1 (if (%eq d 0) (%eq (%and s 1) 0) 0)) s t))
            k))))))
;; A decimal text as the nearest float, or nil. Its first 18 digits make a number between W and W + 1; where both ends
;; of all that is not known round to one float, it is that one, and else the digits are compared as whole numbers.
(os.sym2f
  (fn (s)
    (let ((c (%symbyte s 0))
          (from (if (%eq c 45) 1 (if (%eq c 43) 1 0)))
          (a (os-digits-end s from))
          (b (if (%eq (%symbyte s a) 46) (os-digits-end s (%add a 1)) a))
          (end (%byte-len s))
          (ec (%symbyte s b)))
      (if (%lt from (if (%lt a b) (%sub b 1) b))
        (if (%eq b end)
          (os-signed c (os-decimal s from a b 0))
          (if (if (%eq ec 101) 1 (%eq ec 69))
            (let ((d (%symbyte s (%add b 1))) (f (%add b (if (%eq d 45) 2 (if (%eq d 43) 2 1)))))
              (if (if (%lt f end) (%eq (os-digits-end s f) end) 0)
                (let ((n (os-exp-in s f 0))) (os-signed c (os-decimal s from a b (if (%eq d 45) (%sub 0 n) n))))
                (quote ())))
            (quote ())))
        (quote ())))))
(os-signed (fn (c x) (if (%eq c 45) (%fmul x -1.0) x)))
(os-digit? (fn (c) (if (%lt 47 c) (%lt c 58) 0)))
(os-digits-end (fn (s i) (if (os-digit? (%symbyte s i)) (os-digits-end s (%add i 1)) i)))
(os-exp-in
  (fn (s i n)
    (let ((c (%symbyte s i)))
      (if (%lt c 0) n (os-exp-in s (%add i 1) (if (%lt n 100000) (%add (%mul n 10) (%sub c 48)) n))))))
(os-zeros-end
  (fn (s i b)
    (if (%lt i b) (let ((c (%symbyte s i))) (if (if (%eq c 48) 1 (%eq c 46)) (os-zeros-end s (%add i 1) b) i)) i)))
(os-decimal
  (fn (s i a b e)
    (let ((z (os-zeros-end s i b)))
      (if (%eq z b) 0.0 (os-first s z a b (if (%lt a z) (%sub e (%sub (%sub z a) 1)) e) 0 0)))))
(os-first
  (fn (s i a b e w n)
    (if (if (%lt i b) (%lt n 18) 0)
      (let ((c (%symbyte s i)))
        (if (%eq c 46)
          (os-first s (%add i 1) a b e w n)
          (os-first s (%add i 1) a b (if (%lt a i) (%sub e 1) e) (%add (%mul w 10) (%sub c 48)) (%add n 1))))
      (let ((q (%add e (if (%lt i a) (%sub a i) 0))) (more (%lt (os-zeros-end s i b) b)))
        (if (%lt 310 (%add q n))
          (%bitsf OS-INF)
          (if (%lt (%add q n) -326)
            0.0
            (if (if more 0 (if (%lt w OS-ONE) (if (%lt -23 q) (%lt q 23) 0) 0))
              (if (%lt q 0) (%fdiv (%i2f w) (os-ten-float (%sub 0 q))) (%fmul (%i2f w) (os-ten-float q)))
              (let ((g (os-ten q))
                    (lo (os-scaled w (%car g) (%cdr g) q))
                    (hi (os-scaled (if more (%add w 1) w) (%car g) (%add (%cdr g) 1) q)))
                (if (%feq lo hi) lo (os-exact s i b w q lo hi))))))))))
;; W * G / 2^126 * 2^(the exponent of 10^Q) as the nearest float, where G's low word may be a whole 2^63.
(os-bits (fn (x n) (if (%eq x 0) n (os-bits (%shr x 1) (%add n 1)))))
(os-scaled
  (fn (w g1 g0 q)
    (let ((l (%sub 63 (os-bits w 0)))
          (v (%shl w l))
          (m (%add (%and (%mul v g1) OS-MAG) (if (%lt g0 0) v (os-over v g0))))
          (t (%add (os-over v g1) (os-carry m)))
          (one (if (%lt t 4611686018427387904) 1 0))
          (p (%or (%shl t one) (if (%eq one 1) (%and (%shr m 62) 1) 0)))
          (e (%sub (%sub (%add (%add (%shr (%mul q 913124641741) 38) 1) 1085) l) one))
          (drop (if (%lt 0 e) 10 (%sub 11 e)))
          (rest (%or (if (%eq (%and (%shl m one) OS-MAG) 0) 0 1) (if (%lt drop 63) (%and p (%sub (%shl 1 drop) 1)) p)))
          (half (if (%lt drop 64) (%shl 1 (%sub drop 1)) OS-MAG))
          (k (if (%lt drop 63) (%shr p drop) 0))
          (up (if (%lt half rest) 1 (if (%eq half rest) (%and k 1) 0)))
          (r (%add k up))
          (bits (if (%lt 0 e) (%add r (%shl (%sub e 1) 52)) r)))
      (if (%lt 2046 e) (%bitsf OS-INF) (%bitsf (if (%lt bits OS-INF) bits OS-INF))))))
;; LO and HI are neighbours: the text is above the point half way between them, below it or on it.
(os-exact
  (fn (s i b w q lo hi)
    (let ((bl (%fbits lo))
          (e (%shr bl 52))
          (m (%add (%mul 2 (os-whole bl e)) 1))
          (p (%sub (os-least e) 1076))
          (d (os-all-digits s i b (os-large w) 0))
          (ten (%sub q (%cdr d)))
          (left (if (%lt 0 ten) (os-large-tens (%car d) ten) (%car d)))
          (right (if (%lt ten 0) (os-large-tens (os-large m) (%sub 0 ten)) (os-large m)))
          (c
            (if (%lt p 0)
              (os-large-cmp (os-large-shl left (%sub 0 p)) right 0)
              (os-large-cmp left (os-large-shl right p) 0))))
      (if (%lt c 0) lo (if (%lt 0 c) hi (if (%eq (%and bl 1) 0) lo hi))))))
(os-large (fn (n) (if (%eq n 0) (quote ()) (%cons (%and n 268435455) (os-large (%shr n 28))))))
(os-large-by
  (fn (xs k c)
    (if (%null? xs)
      (os-large c)
      (let ((n (%add (%mul (%car xs) k) c))) (%cons (%and n 268435455) (os-large-by (%cdr xs) k (%shr n 28)))))))
(os-large-tens
  (fn (xs k)
    (if (%lt 8 k) (os-large-tens (os-large-by xs 100000000 0) (%sub k 8)) (os-large-by xs (os-ten-int k 1) 0))))
(os-large-shl (fn (xs k) (if (%lt 27 k) (%cons 0 (os-large-shl xs (%sub k 28))) (os-large-by xs (%shl 1 k) 0))))
(os-large-cmp
  (fn (xs ys c)
    (if (%null? xs)
      (if (%null? ys) c -1)
      (if (%null? ys)
        1
        (os-large-cmp (%cdr xs) (%cdr ys) (if (%eq (%car xs) (%car ys)) c (if (%lt (%car xs) (%car ys)) -1 1)))))))
(os-all-digits
  (fn (s i b xs n)
    (if (%lt i b)
      (let ((c (%symbyte s i)))
        (if (%eq c 46)
          (os-all-digits s (%add i 1) b xs n)
          (os-all-digits s (%add i 1) b (os-large-by xs 10 (%sub c 48)) (%add n 1))))
      (%cons xs n))))
;; Data as text. A text goes as it is, or, to be read back (READ 1), in quotes where its bytes would read as something
;; else.
;; What is written so far is (PARTS . SEEN): the parts from the last one on, and the blocks written, as a tree by their
;; address.
(os.sys-text
  (fn (x)
    (if (%eq? (%kind x) (quote sym))
      (os-real x)
      (if (%eq? (%kind x) (quote int)) (os.sys-text@int x) (os-said (os-say x 0 (%cons (quote ()) (quote ()))))))))
(os.sys-show (fn (x) (os-said (os-say x 1 (%cons (quote ()) (quote ()))))))
(os-said
  (fn (w)
    (os.symbytes
      (os-labels (os-turned (%car w) (quote ())) (if (%null? (%cdr w)) (quote ()) (os-again (%car w) (quote ())))
        (quote ()) 0 (quote ())))))
(os-and (fn (part w) (%cons (%cons part (%car w)) (%cdr w))))
(os-turned (fn (xs got) (if (%null? xs) got (os-turned (%cdr xs) (%cons (%car xs) got)))))
(os.sys-text@int
  (fn (n0)
    (let ((n (%or n0 0))
          (m (if (%lt n 0) n (%sub 0 n)))
          (k (os-int-len m 1))
          (t (%blank (if (%lt n 0) (%add k 1) k)))
          (s (if (%lt n 0) (%byte-set t 0 45) 0))
          (d (os-int-end t (%sub (%byte-len t) 1) m)))
      t)))
(os-int-len (fn (n k) (if (%lt -10 n) k (if (%lt -100 n) (%add k 1) (os-int-len (%div n 100) (%add k 2))))))
(os-int-end
  (fn (t at n)
    (let ((q (%div n 10)) (b (%byte-set t at (%add 48 (%sub (%mul q 10) n)))))
      (if (%eq q 0) t (os-int-end t (%sub at 1) q)))))
(os-int-codes
  (fn (n got)
    (let ((q (%div n 10)) (d (%sub n (%mul q 10))) (more (%cons (%add 48 (if (%lt d 0) (%sub 0 d) d)) got)))
      (if (%eq q 0) more (os-int-codes q more)))))
(os-say
  (fn (x read w)
    (let ((k (%kind x)))
      (if (%eq? k (quote int))
        (os-and (os.sys-text@int x) w)
        (if (%eq? k (quote sym))
          (%cons (os-say-text (os-real x) (if (%ptr? x) read 0) (%car w)) (%cdr w))
          (if (%eq? k (quote list))
            (os-say-list x read (os-and 40 w))
            (if (%eq? k (quote float))
              (os-and (os-float-text x) w)
              (if (%eq? k (quote ptr))
                (if (%eq read 1)
                  (os-say-block x w)
                  (os-and 62 (os-and (os.sys-text@int (%len x)) (os-and (quote "#<block ") w))))
                (os-and (if (%null? x) (quote "()") (if (%eq? k (quote fn)) (quote "#<fn>") (quote "#<object>")))
                  w)))))))))
(os-say-list
  (fn (x read w)
    (let ((more (os-say (%car x) read w)) (rest (%cdr x)))
      (if (%null? rest)
        (os-and 41 more)
        (if (%eq? (%kind rest) (quote list))
          (os-say-list rest read (os-and 32 more))
          (os-and 41 (os-say rest read (os-and (quote " . ") more))))))))
;; A float as short as it reads back: with a point up to sixteen digits before it and three zeros behind it, and with an
;; exponent past that.
(os-float-text
  (fn (x)
    (if (%feq x x)
      (let ((t (os.f2sym x))
            (neg (%eq (%symbyte t 0) 45))
            (from (if neg 1 0))
            (sign (if neg (quote "-") (quote "")))
            (at (%find t (quote "e") 0))
            (one (%slice t from (%add from 1)))
            (more (%slice t (%add from 2) at))
            (e (os-int-in t (%add at 1))))
        (if (%lt at 0)
          (%symcat sign (quote "1.0e999"))
          (if (if (%lt -5 e) (%lt e 16) 0)
            (if (%feq x 0.0)
              (%symcat sign (quote "0.0"))
              (if (%lt e 0)
                (%symcat sign
                  (os.symbytes (%cons (quote "0.") (os-times 48 (%sub -1 e) (%cons one (%cons more (quote ())))))))
                (let ((n (%byte-len more)))
                  (%symcat sign
                    (os.symbytes
                      (%cons one
                        (if (%lt e n)
                          (%cons (%slice more 0 e) (%cons (quote ".") (%cons (%slice more e n) (quote ()))))
                          (%cons more (os-times 48 (%sub e n) (quote (".0")))))))))))
            (%symcat sign
              (os.symbytes
                (%cons one
                  (%cons (if (%eq (%byte-len more) 0) (quote "") (quote "."))
                    (%cons more (%cons (%slice t at (%byte-len t)) (quote ()))))))))))
      (quote "NaN"))))
(os-times (fn (c n got) (if (%lt 0 n) (os-times c (%sub n 1) (%cons c got)) got)))
(os-int-in (fn (t i) (if (%eq (%symbyte t i) 45) (%sub 0 (os-exp-in t (%add i 1) 0)) (os-exp-in t i 0))))
(os-say-text
  (fn (t read got)
    (if (if (%eq read 0) 1 (os-plain t))
      (%cons t got)
      (let ((ok (os-utf8 t 0)))
        (if (if ok (%eq (os-odd-word t) 0) 0)
          (%cons t got)
          (%cons (quote "\"") (os-escaped t 0 0 ok (%cons (quote "\"") got))))))))
(os-escaped
  (fn (t from i ok got)
    (let ((c (%symbyte t i)))
      (if (%lt c 0)
        (%cons (%slice t from i) got)
        (if (if (%eq c 34) 1 (%eq c 92))
          (os-escaped t (%add i 1) (%add i 1) ok (%cons c (%cons 92 (%cons (%slice t from i) got))))
          (if (if ok 1 (if (%lt 31 c) (%lt c 127) 0))
            (os-escaped t from (%add i 1) ok got)
            (os-escaped t (%add i 1) (%add i 1) ok
              (%cons (os-hex (%and c 15))
                (%cons (os-hex (%shr c 4)) (%cons (quote "\\x") (%cons (%slice t from i) got)))))))))))
(os-hex (fn (n) (if (%lt n 10) (%add 48 n) (%add 87 n))))
(os-letter? (fn (c) (let ((l (%or c 32))) (if (%lt 96 l) (%lt l 123) 0))))
;; A name as it stands: no other reading starts with its first byte, and no byte of it ends a word.
(os-plain
  (fn (t)
    (let ((c (%symbyte t 0)))
      (if (if (%eq c 37) 1 (if (os-letter? c) (if (%eq (%or c 32) 105) 0 (if (%eq (%or c 32) 110) 0 1)) 0))
        (os-plain-from t 1)
        0))))
(os-plain-from
  (fn (t i)
    (let ((c (%symbyte t i)))
      (if (%lt c 0)
        1
        (if (if (%lt 32 c) (if (%lt c 127) (if (os-ends? c) 0 (if (%eq c 92) 0 1)) 0) 0)
          (os-plain-from t (%add i 1))
          0)))))
(os-ends?
  (fn (c)
    (if (%lt c 45) (if (%eq c 34) 1 (if (%lt 38 c) (if (%lt c 42) 1 (%eq c 44)) 0)) (if (%eq c 59) 1 (%eq c 96)))))
;; 1 for a text that would not read back as itself: empty, nil, a dot, a number or with a byte or a space that ends a
;; word.
(os-odd-word
  (fn (t)
    (let ((c (%symbyte t 0)) (from (os-past t 0 43 45)) (d (%symbyte t (os-past t from 46 46))))
      (if
        (if (%lt c 0)
          1
          (if (%eq c 35)
            1
            (if (%eq? t (quote "nil"))
              1
              (if (%eq? t (quote "."))
                1
                (if (os-digit? d) 1 (os-infinite (os-low-text t (if (if (%eq c 43) 1 (%eq c 45)) 1 0))))))))
        1
        (os-ended t 0)))))
(os-past (fn (t i a b) (let ((c (%symbyte t i))) (if (if (%eq c a) 1 (%eq c b)) (os-past t (%add i 1) a b) i))))
(os-low-text (fn (t from) (if (%lt 9 (%byte-len t)) (quote "") (os.symbytes (os-low-codes t from)))))
(os-low-codes
  (fn (t i)
    (let ((c (%symbyte t i)))
      (if (%lt c 0) (quote ()) (%cons (if (os-letter? c) (%or c 32) c) (os-low-codes t (%add i 1)))))))
(os-infinite (fn (t) (if (%eq? t (quote "inf")) 1 (if (%eq? t (quote "nan")) 1 (%eq? t (quote "infinity"))))))
(os-ended
  (fn (t i)
    (let ((c (%symbyte t i)))
      (if (%lt c 0)
        0
        (if (if (os-ends? c) 1 (if (%eq c 92) 1 (if (%lt c 128) (os-blank? c) (os-wide-blank t i c))))
          1
          (os-ended t (%add i 1)))))))
(os-blank? (fn (c) (if (%eq c 32) 1 (if (%lt 8 c) (%lt c 14) 0))))
(os-wide-blank
  (fn (t i c)
    (let ((d (%symbyte t (%add i 1))) (e (%symbyte t (%add i 2))))
      (if (%eq c 194)
        (if (%eq d 133) 1 (%eq d 160))
        (if (%eq c 225)
          (if (%eq d 154) (%eq e 128) 0)
          (if (%eq c 226)
            (if (%eq d 128)
              (if (%lt e 139) 1 (if (%eq e 168) 1 (if (%eq e 169) 1 (%eq e 175))))
              (if (%eq d 129) (%eq e 159) 0))
            (if (%eq c 227) (if (%eq d 128) (%eq e 128) 0) 0)))))))
(os-utf8
  (fn (t i)
    (let ((c (%symbyte t i)))
      (if (%lt c 128)
        (if (%lt c 0) 1 (os-utf8 t (%add i 1)))
        (let ((d (%symbyte t (%add i 1))))
          (if (%lt c 224)
            (if (if (%lt 193 c) (os-tail? d) 0) (os-utf8 t (%add i 2)) 0)
            (if (if (os-tail? d) (os-tail? (%symbyte t (%add i 2))) 0)
              (if (%lt c 240)
                (if (if (%eq c 224) (%lt 159 d) (if (%eq c 237) (%lt d 160) 1)) (os-utf8 t (%add i 3)) 0)
                (if (if (%lt c 245) (if (%eq c 240) (%lt 143 d) (if (%eq c 244) (%lt d 144) 1)) 0)
                  (if (os-tail? (%symbyte t (%add i 3))) (os-utf8 t (%add i 4)) 0)
                  0))
              0)))))))
(os-tail? (fn (c) (if (%lt 127 c) (%lt c 192) 0)))
;; A block that is reached twice is written once, #N=#[ ... ], and as #N# from then on. While writing, (0 . ID) stands
;; before a block and (1 . ID) for one written before; the labels are given at the end, to the blocks that were met
;; again, in the order they were written in.
;; A tree holds what a number stands for: ((KEY . VALUE) LEFT . RIGHT), with the places by the key's bits mixed.
(os-mix (fn (a) (%and (%xor (%mul a 2654435761) (%shr a 7)) 1073741823)))
(os-tree-at
  (fn (t k)
    (if (%null? t)
      -1
      (let ((e (%car t)))
        (if (%eq (%car e) k)
          (%cdr e)
          (os-tree-at (if (%lt (os-mix k) (os-mix (%car e))) (%car (%cdr t)) (%cdr (%cdr t))) k))))))
(os-tree-with
  (fn (t k v)
    (if (%null? t)
      (%cons (%cons k v) (%cons (quote ()) (quote ())))
      (let ((e (%car t)) (l (%car (%cdr t))) (r (%cdr (%cdr t))))
        (if (%eq (%car e) k)
          t
          (if (%lt (os-mix k) (os-mix (%car e)))
            (%cons e (%cons (os-tree-with l k v) r))
            (%cons e (%cons l (os-tree-with r k v)))))))))
(os-say-block
  (fn (x w)
    (let ((seen (%cdr w))
          (n (if (%null? seen) 0 (%car seen)))
          (tree (if (%null? seen) seen (%cdr seen)))
          (id (os-tree-at tree (%addr x))))
      (if (%lt -1 id)
        (os-and (%cons 1 id) w)
        (os-and (quote " ]")
          (os-say-fields x 0 (%len x)
            (%cons (%cons (quote "#[") (%cons (%cons 0 n) (%car w)))
              (%cons (%add n 1) (os-tree-with tree (%addr x) n)))))))))
(os-say-fields (fn (x i n w) (if (%lt i n) (os-say-fields x (%add i 1) n (os-say (%load x i) 1 (os-and 32 w))) w)))
(os-again
  (fn (xs t)
    (if (%null? xs)
      t
      (let ((p (%car xs)))
        (os-again (%cdr xs)
          (if (if (%eq? (%kind p) (quote list)) (%eq (%car p) 1) 0) (os-tree-with t (%cdr p) 0) t))))))
(os-labels
  (fn (xs again t n got)
    (if (%null? xs)
      (os-turned got (quote ()))
      (let ((p (%car xs)))
        (if (%eq? (%kind p) (quote list))
          (let ((id (%cdr p)))
            (if (%eq (%car p) 1)
              (os-labels (%cdr xs) again t n (%cons 35 (%cons (os.sys-text@int (os-tree-at t id)) (%cons 35 got))))
              (if (%lt (os-tree-at again id) 0)
                (os-labels (%cdr xs) again t n got)
                (os-labels (%cdr xs) again (os-tree-with t id n) (%add n 1)
                  (%cons 61 (%cons (os.sys-text@int n) (%cons 35 got)))))))
          (os-labels (%cdr xs) again t n (%cons p got)))))))
;; A text as data: what is read is (FORM AT . LABELS), with the place after it and the labelled blocks so far. In code
;; (MODE 0) a string stands for (quote "s") and nil is a name; under a quote is data (1), under a quasiquote a template
;; (2).
(os.sys-parse (fn (t) (let ((s (os-real t))) (os-read-all s (os-blank s 0) (quote ()) (quote ())))))
(os-read-all
  (fn (s at labels got)
    (if (%lt at (%byte-len s))
      (let ((r (os-read s at 0 labels)))
        (os-read-all s (os-blank s (%car (%cdr r))) (%cdr (%cdr r)) (%cons (%car r) got)))
      (os-turned got (quote ())))))
(os-read-to (fn (x at labels) (%cons x (%cons at labels))))
(os-line
  (fn (s at i n)
    (let ((e (%find s (quote "\n") i))) (if (if (%lt e 0) 1 (%le at e)) n (os-line s at (%add e 1) (%add n 1))))))
(os-read-die
  (fn (s at why)
    (os-die
      (os.symbytes
        (%cons (quote "qc read: line ")
          (%cons (os.sys-text@int (os-line s at 0 1)) (%cons (quote ": ") (%cons why (quote ())))))))))
(os-blank
  (fn (s at)
    (let ((c (%symbyte s at)))
      (if (%eq c 59)
        (let ((e (%find s (quote "\n") at))) (if (%lt e 0) (%byte-len s) (os-blank s e)))
        (if (os-space? c) (os-blank s (%add at 1)) at)))))
(os-space? (fn (c) (if (%eq c 32) 1 (if (%lt 8 c) (if (%lt c 14) (if (%eq c 11) 0 1) 0) 0))))
(os-read
  (fn (s at mode labels)
    (let ((c (%symbyte s at)) (d (%symbyte s (%add at 1))))
      (if (%eq c 40)
        (os-read-list s (os-blank s (%add at 1)) mode mode labels (quote ()) 0 -1)
        (if (%eq c 34)
          (os-read-string s (%add at 1) (os-string-end s (%add at 1)) mode labels)
          (if (%eq c 41)
            (os-read-die s at (quote "unexpected ')'"))
            (if (%eq c 39)
              (os-read-under s (%add at 1) mode (quote "quote") labels)
              (if (%eq c 96)
                (os-read-under s (%add at 1) mode (quote "quasiquote") labels)
                (if (%eq c 44)
                  (if (%eq d 64)
                    (os-read-under s (%add at 2) mode (quote "unquote-splicing") labels)
                    (os-read-under s (%add at 1) mode (quote "unquote") labels))
                  (if (if (%eq c 35) (%eq d 91) 0)
                    (os-read-block s (os-blank s (%add at 2)) mode -1 labels (quote ()))
                    (if (if (%eq c 35) (os-digit? d) 0)
                      (os-read-label s (%add at 1) (os-digits-end s (%add at 1)) mode labels)
                      (let ((e (os-atom-end s at))) (os-read-to (os-atom s at e mode) e labels)))))))))))))
(os-mode-under
  (fn (mode head)
    (if (%eq mode 0)
      (if (%eq? head (quote "quote")) 1 (if (%eq? head (quote "quasiquote")) 2 0))
      (if (%eq mode 2) (if (%eq? head (quote "unquote")) 0 (if (%eq? head (quote "unquote-splicing")) 0 2)) mode))))
(os-read-under
  (fn (s from mode head labels)
    (let ((at (os-blank s from))
          (r
            (if (%lt at (%byte-len s))
              (os-read s at (os-mode-under mode head) labels)
              (os-read-die s at (quote "nothing after a quote prefix")))))
      (%cons (%cons head (%cons (%car r) (quote ()))) (%cdr r)))))
;; As data, a bare dot before the last form makes that form the tail: DOT is how many forms were before it.
(os-read-list
  (fn (s at outer mode labels got n dot)
    (let ((c (%symbyte s at)))
      (if (%lt c 0)
        (os-read-die s at (quote "unclosed '('"))
        (if (%eq c 41)
          (os-read-to (os-read-listed got (if (%eq outer 1) (if (%lt 0 dot) (%eq (%add dot 2) n) 0) 0)) (%add at 1)
            labels)
          (let ((d (if (if (%eq c 46) (%eq (%symbyte s (%add at 1)) 32) 0) n dot))
                (r (os-read s at mode labels))
                (x (%car r)))
            (os-read-list s (os-blank s (%car (%cdr r))) outer
              (if (%eq n 0) (if (%eq? (%kind x) (quote sym)) (os-mode-under outer x) mode) mode) (%cdr (%cdr r))
              (%cons x got) (%add n 1) d)))))))
(os-read-listed
  (fn (got tail)
    (if (if tail (%null? got) 1) (os-turned got (quote ())) (os-turned (os-next (os-next got)) (%car got)))))
(os-read-block
  (fn (s at mode label labels got)
    (let ((c (%symbyte s at)))
      (if (%lt c 0)
        (os-read-die s at (quote "unclosed '#['"))
        (if (%eq c 93)
          (let ((n (os-count got 0)) (b (%alloc n)) (z (os-fields b n got)))
            (os-read-to b (%add at 1) (if (%lt label 0) labels (%cons (%cons label b) labels))))
          (let ((r (os-read s at mode labels)))
            (os-read-block s (os-blank s (%car (%cdr r))) mode label (%cdr (%cdr r)) (%cons (%car r) got))))))))
(os-read-label
  (fn (s from end mode labels)
    (let ((c (%symbyte s end)) (n (os-exp-in (%slice s from end) 0 0)))
      (if (%eq c 35)
        (os-read-to (os-labelled s from n labels) (%add end 1) labels)
        (if (if (%eq c 61) (if (%eq (%symbyte s (%add end 1)) 35) (%eq (%symbyte s (%add end 2)) 91) 0) 0)
          (os-read-block s (os-blank s (%add end 3)) mode n labels (quote ()))
          (os-read-die s from (if (%eq c 61) (quote "a label names a block") (quote "a label ends with = or #"))))))))
(os-labelled
  (fn (s at n rows)
    (if (%null? rows)
      (os-read-die s at (quote "a label before its block ends"))
      (if (%eq? (%car (%car rows)) n) (%cdr (%car rows)) (os-labelled s at n (%cdr rows))))))
(os-read-string
  (fn (s at e mode labels)
    (let ((plain (%eq (%symbyte s e) 34))
          (r (if plain (%cons e (quote ())) (os-read-escaped s e (%cons (%slice s at e) (quote ())))))
          (x (if plain (%slice s at e) (os.symbytes (os-turned (%cdr r) (quote ()))))))
      (os-read-to (if (%eq mode 0) (%cons (quote "quote") (%cons x (quote ()))) x) (%add (%car r) 1) labels))))
(os-string-end
  (fn (s i)
    (let ((c (%symbyte s i))) (if (if (%eq c 34) 1 (if (%eq c 92) 1 (%lt c 0))) i (os-string-end s (%add i 1))))))
;; (WHERE THE QUOTE IS . PARTS), the last part first.
(os-read-escaped
  (fn (s i got)
    (let ((c (%symbyte s i)) (d (%symbyte s (%add i 1))))
      (if (%eq c 34)
        (%cons i got)
        (if (%lt c 0)
          (os-read-die s i (quote "unclosed string"))
          (if (%eq c 92)
            (if (%eq d 120)
              (let ((h (os-hex-in (%symbyte s (%add i 2)))) (l (os-hex-in (%symbyte s (%add i 3)))))
                (if (if (%lt h 0) 1 (%lt l 0))
                  (os-read-die s i (quote "bad \\x escape"))
                  (os-read-escaped s (%add i 4) (%cons (%add (%shl h 4) l) got))))
              (if (%eq d 10)
                (os-read-escaped s (os-margin-end s (%add i 2)) got)
                (os-read-escaped s (%add i 2)
                  (%cons
                    (if (%eq d 110)
                      10
                      (if (%eq d 116)
                        9
                        (if (%eq d 114)
                          13
                          (if (%eq d 48)
                            0
                            (if (if (%eq d 92) 1 (%eq d 34)) d (os-read-die s i (quote "unknown escape")))))))
                    got))))
            (let ((e (os-string-end s i))) (os-read-escaped s e (%cons (%slice s i e) got)))))))))
;; A \ at the end of a line: the text goes on after the next line's margin.
(os-margin-end (fn (s i) (if (%eq (%symbyte s i) 32) (os-margin-end s (%add i 1)) i)))
(os-hex-in
  (fn (c) (if (os-digit? c) (%sub c 48) (let ((l (%or c 32))) (if (if (%lt 96 l) (%lt l 103) 0) (%sub l 87) -1)))))
(os-atom-end
  (fn (s i)
    (let ((c (%symbyte s i))) (if (if (%lt c 0) 1 (if (os-space? c) 1 (os-ends? c))) i (os-atom-end s (%add i 1))))))
(os-atom
  (fn (s at e mode)
    (let ((c (%symbyte s at)) (t (%slice s at e)))
      (if (if (os-digit? c) 1 (if (%eq c 45) (os-digit? (%symbyte s (%add at 1))) 0))
        (let ((x (os-number t (if (%eq c 45) 1 0)))) (if (%null? x) t x))
        (if (%eq? t (quote "#t"))
          (quote #t)
          (if (%eq? t (quote "#f")) (quote #f) (if (if (%eq mode 0) 0 (%eq? t (quote "nil"))) (quote ()) t)))))))
(os-number
  (fn (t from)
    (if (if (%eq (%symbyte t from) 48) (%eq (%symbyte t (%add from 1)) 120) 0)
      (let ((n (%byte-len t)) (at (%add from 2)))
        (if (if (%lt at n) (if (%lt n (%add at 17)) (%eq (os-hex-end t at) n) 0) 0)
          (let ((v (os-hex-value t at 0))) (if (%eq from 1) (%sub 0 v) v))
          (quote ())))
      (if (%eq (os-digits-end t from) (%byte-len t))
        (let ((v (os-down t from 0)))
          (if (%null? v) (os.sym2f t) (if (%eq from 1) v (if (%eq v (%shl 1 63)) (os.sym2f t) (%sub 0 v)))))
        (os.sym2f t)))))
(os-hex-end (fn (t i) (if (%lt (os-hex-in (%symbyte t i)) 0) i (os-hex-end t (%add i 1)))))
(os-hex-value
  (fn (t i v) (let ((c (%symbyte t i))) (if (%lt c 0) v (os-hex-value t (%add i 1) (%or (%shl v 4) (os-hex-in c)))))))
;; The digits as a number below 0, where there is room for one more than above it; nil when there is none.
(os-down
  (fn (t i v)
    (let ((c (%symbyte t i)) (d (%sub c 48)))
      (if (%lt c 0)
        v
        (if (if (%lt v -922337203685477580) 1 (if (%eq v -922337203685477580) (%lt 8 d) 0))
          (quote ())
          (os-down t (%add i 1) (%sub (%mul v 10) d)))))))
(os-fields
  (fn (b i xs) (if (%null? xs) 0 (let ((z (%store b (%sub i 1) (%car xs)))) (os-fields b (%sub i 1) (%cdr xs))))))
;; What compiled code calls by its place in the word S-FAR: what goes wrong, room, and the operations on text past their
;; short ways.
;; They stand in the order of the names FAR-...
(os-filled (fn (xs) (let ((n (os-count xs 0)) (b (%alloc n)) (z (os-fields b n (os-turned xs (quote ()))))) b)))
(os-boot
  (%poke (gc-at S-FAR)
    (os-filled
      (%cons os-fault
        (%cons heap-made
          (%cons os-slice
            (%cons os-symcat
              (%cons os-hash
                (%cons os-symbyte
                  (%cons os-byte-len
                    (%cons os-byte-set
                      (%cons os-get32
                        (%cons os-get64 (%cons os-put32 (%cons os-put64 (%cons seg-overflow (quote ())))))))))))))))))
(os-fault
  (fn (code w)
    (let ((c (%and code 15)))
      (os-dies
        (if (%eq c F-INT)
          (os-got (quote "expected an int, got ") w)
          (if (%eq c F-FLOAT)
            (os-got (quote "expected a float, got ") w)
            (if (%eq c F-BLOCK)
              (os-got (quote "expected a heap block, got ") w)
              (if (%eq c F-INDEX)
                (quote "block index out of range")
                (if (%eq c F-DIV)
                  (quote "division by zero")
                  (if (%eq c F-PAIR)
                    (os-got (quote "expected a pair, got ") w)
                    (if (%eq c F-FN)
                      (os.symbytes
                        (%cons (quote "cannot apply ")
                          (%cons (os-shortly w)
                            (%cons (quote " to ") (%cons (os.sys-text@int (%shr code 4)) (quote (" operands")))))))
                      (if (%eq c F-UNBOUND)
                        (os-got (quote "unbound ") w)
                        (if (%eq c F-SPENT) (quote "the heap reserve is spent") (quote "fault"))))))))))))))
;; What was got is said by its text or number, and all else by its kind: a fault prints no data.
(os-got (fn (what w) (%symcat what (os-shortly w))))
(os-shortly
  (fn (w)
    (let ((k (%kind w)))
      (if (%eq? k (quote sym))
        (os-real w)
        (if (%eq? k (quote int)) (os.sys-text@int w) (if (%null? w) (quote "()") (os-real k)))))))
(os-text-in
  (fn (s) (if (%eq? (%kind s) (quote sym)) (os-real s) (os-die (os-got (quote "expected a symbol, got ") s)))))
(os-within (fn (i n) (if (%lt i 0) 0 (if (%lt n i) n i))))
(os-ascii? (fn (s) (%eq (%read 1 (%add (%addr s) (%add (%shl STR-HASH 3) 7))) 1)))
(os-ascii! (fn (s yes) (let ((z (if yes (%write 1 (%add (%addr s) (%add (%shl STR-HASH 3) 7)) 1) 0))) s)))
(os-slice
  (fn (s from to)
    (let ((t (os-text-in s))
          (j (os-within to (%byte-len t)))
          (i (os-within from j))
          (new (%blank (%sub j i)))
          (m (os-move t i new 0 (%sub j i))))
      (os-ascii! new (os-ascii? t)))))
(os-symcat
  (fn (a b)
    (let ((x (os-text-in a))
          (y (os-text-in b))
          (n (%byte-len x))
          (new (%blank (%add n (%byte-len y))))
          (m (os-move x 0 new 0 n))
          (k (os-move y 0 new n (%byte-len y))))
      (os-ascii! new (if (os-ascii? x) (os-ascii? y) 0)))))
(os-mixed
  (fn (x)
    (let ((a (%mul (%xor x (%and (%shr x 33) 2147483647)) -49064778989728563))
          (b (%mul (%xor a (%and (%shr a 33) 2147483647)) -4265267296055464877)))
      (%and (%xor b (%and (%shr b 33) 2147483647)) 140737488355327))))
;; A block, a pair or a function goes by where it is, counted from the state. Of an image that will be packed each place
;; that is asked for is noted;
;; what was packed since goes by its first place: S-MOVED has pairs of the new place and the old one, by the new place
;; (heap-packed in heap.qc).
(os-place
  (fn (a)
    (let ((t (gc-at S-MOVED)) (at (gc-st S-MOVED)))
      (if (%eq at 0)
        a
        (if (%ptr? (heap-word t))
          (if (%lt a (gc-st S-BITS)) (os-first-place a (%add at 8) (%shr (gc-size (%word at)) 4)) a)
          (let ((was (%add (gc-st S-MARKS) PACK-WAS))
                (i (os-old-place a (%add (gc-st S-MARKS) PACK-HASHED) 0 (%word (%sub was 8)))))
            (if (%lt i 0)
              (let ((x (%poke at a)) (y (gc-set S-MOVED (%add at 8)))) a)
              (%add (gc-st S-HEAP-LO) (%word (%add was (%shl i 3)))))))))))
;; In a heap that was opened again: which of the places that had their hash before A is, or -1. They lie in order.
(os-old-place
  (fn (a places lo hi)
    (if (%lt lo hi)
      (let ((mid (%shr (%add lo hi) 1)) (p (%word (%add places (%shl mid 3)))))
        (if (%eq p a) mid (if (%lt p a) (os-old-place a places (%add mid 1) hi) (os-old-place a places lo mid))))
      -1)))
(os-first-place
  (fn (a pairs n)
    (if (%lt 1 n)
      (let ((h (%shr n 1)) (mid (%add pairs (%shl h 4))))
        (if (%lt a (%word mid)) (os-first-place a pairs h) (os-first-place a mid (%sub n h))))
      (if (%eq (%word pairs) a) (%add (gc-st S-BASE) (%word (%add pairs 8))) a))))
(os-hash
  (fn (x)
    (let ((k (%kind x)))
      (if (%eq? k (quote int))
        (os-mixed x)
        (if (%eq? k (quote float))
          (os-mixed (if (%feq x 0.0) 0 (%add (%fbits x) (%shl FLOAT-TAG TAG-SHIFT))))
          (if (%ptr? x) (os-mixed (%sub (os-place (%addr x)) (%state))) 0))))))
(os-symbyte (fn (s i) (let ((t (os-text-in s))) (if (%lt i 0) -1 (if (%lt i (%byte-len t)) (%symbyte t i) -1)))))
(os-byte-len (fn (s) (%byte-len (os-text-in s))))
(os-bad-index (fn () (os-die (quote "string index out of range"))))
(os-byte-set
  (fn (s i x)
    (if (if (%ptr? s) (if (%lt i 0) 0 (%lt i (%byte-len s))) 0)
      (let ((w (%byte-set s i (%and x 255)))) x)
      (os-bad-index))))
(os-get32 (fn (s i) (os-bad-index)))
(os-get64 (fn (s i) (os-bad-index)))
(os-whole?
  (fn (s i n) (if (%eq? (%kind s) (quote sym)) (if (%ptr? s) (if (%lt i 0) 0 (%le i (%sub (%byte-len s) n))) 0) 0)))
(os-put32 (fn (s i x) (if (os-whole? s i 4) (let ((w (%put32 s i (%and x OS-LOW)))) x) (os-bad-index))))
(os-put64
  (fn (s i x)
    (if (os-whole? s i 8)
      (let ((lo (%put32 s i (%and x OS-LOW))) (hi (%put32 s (%add i 4) (%and (%shr x 32) OS-LOW)))) x)
      (os-bad-index))))
(os.sys-args (fn () (%peek (gc-at S-ARGV))))
(os.sys-set-args (fn (xs) (let ((z (%poke (gc-at S-ARGV) xs))) 0)))
(os.sys-allocated (fn () (%shr (gc-given-out) 3)))
;; A file that the running one brings with it: its end holds the length of an index and a mark, and a line of the index
;; the names, the place and the length of an entry, with tabs between.
(os.sys-own
  (fn (name)
    (let ((fd (os-file (os-self-path) TO-READ))
          (size (%syscall SYS-SEEK fd 0 2 0 0))
          (f (os-entry fd 0 size name))
          (g (if (%null? f) (os-own-in fd size (quote "data") name) f))
          (h (if (%null? g) (os-own-in fd size (quote "lib") name) g))
          (t (if (%null? h) h (os-part-of fd (%car h) (%cdr h))))
          (c (os-close fd)))
      t)))
(os-count-in
  (fn (t i n) (if (os-digit? (%symbyte t i)) (os-count-in t (%add i 1) (%add (%mul n 10) (%sub (%symbyte t i) 48))) n)))
(os-own-in
  (fn (fd size part name) (let ((e (os-entry fd 0 size part))) (if (%null? e) e (os-entry fd (%car e) (%cdr e) name)))))
(os-part-of
  (fn (fd at n)
    (let ((t (os.bytes-new n)))
      (if (%eq (%syscall SYS-PREAD fd (os-text t) n at 0) n) t (os-die (quote "a file ends too early"))))))
(os-entry
  (fn (fd at n name)
    (if (%lt n 16)
      (quote ())
      (let ((tail (os-part-of fd (%add at (%sub n 16)) 16)))
        (if (%eq (%get64 tail 8) PACK-MAGIC)
          (let ((m (%get64 tail 0)) (index (os-part-of fd (%add at (%sub (%sub n 16) m)) m)))
            (os-entry-in index 0 (os.symbytes (%cons 32 (%cons name (quote (" "))))) at))
          (quote ()))))))
(os-entry-in
  (fn (t from name at)
    (if (%lt from (%byte-len t))
      (let ((e (%find t (quote "\n") from)) (end (if (%lt e 0) (%byte-len t) e)) (tab (%find t (quote "\t") from)))
        (if
          (if (%lt tab 0)
            0
            (if (%lt tab end)
              (%le 0 (%find (os.symbytes (%cons 32 (%cons (%slice t from tab) (quote (" "))))) name 0))
              0))
          (let ((next (%find t (quote "\t") (%add tab 1))))
            (%cons (%add at (os-count-in t (%add tab 1) 0)) (os-count-in t (%add next 1) 0)))
          (os-entry-in t (%add end 1) name at)))
      (quote ()))))
;; Stack segments: the body of a reset, a coroutine or a generator runs on a stack of its own, and leaves it when it
;; ends or waits.
;; A segment is named by the word at its end, which holds what %seg-ask gives. The words below it are its own: what its
;; parent asks, the stack pointers it left and was entered from, and what is said below. Its stack lies below them, and
;; a guard below that.
(SEG-PAGE 65536)
(SEG-BYTES 26279936)
(GUEST-SEG 4259840)
(SEG-ROOM 65536)
(SEG-HEAD 128)
(SEG-UP-ASKED -16)
(SEG-SP -24)
(SEG-UP-SP -32)
(SEG-TRY -40)
(SEG-KONT -48)
(SEG-GCS -56)
(SEG-LATE -64)
(SEG-NEXT -72)
(SEG-WAITS -80)
(SEG-HELD -88)
(SEG-SIZE -96)
(SEG-FRAMES -104)
(SEG-UP-FRAMES -112)
(TRY-OLD 1)
(TRY-UP 2)
(TRY-SP 3)
(seg-of (fn (s i) (%word (%add s i))))
(seg-to (fn (s i n) (%poke (%add s i) n)))
;; The guard below the stack.
(seg-bytes (fn () (if (%ptr? (seg-hook)) GUEST-SEG SEG-BYTES)))
(seg-stack (fn (s) (%sub (%add s 16) (seg-of s SEG-SIZE))))
(seg-limit (fn (s) (%sub s SEG-HEAD)))
(seg-now (fn () (let ((s (gc-st S-SEG))) (if (%eq s 0) (os-die (quote "shift outside reset")) s))))
(os.seg-run (fn (f) (os.seg-bind (%seg-ask) f)))
(os.seg-bind
  (fn (v f)
    (let ((g (if (%eq (gc-st S-ALT) 0) (seg-guard) 0)) (s (seg-new)) (a (%poke s v)))
      (seg-in s (quote ()) (fn (_) (seg-leave s (f (quote ()))))))))
(seg-leave (fn (s r) (seg-ends (%add s SEG-SP) (seg-of s SEG-UP-SP) r)))
(seg-ends (fn (at sp r) (let ((z (%seg-switch at sp r))) (os.exit 1))))
;; Goes on in S, from its start with GO or where it waits with V, and is back when it ends or waits again.
(seg-in
  (fn (s v go)
    (let ((mine (gc-st S-TRY))
          (a (gc-set S-TRY (seg-of s SEG-TRY)))
          (b (seg-to s SEG-NEXT (gc-st S-SEG)))
          (c (gc-set S-SEG s))
          (up (gc-st S-ASKED))
          (d (seg-to s SEG-UP-ASKED up))
          (e (gc-set-at S-ASKED s))
          (up-fr (seg-to s SEG-UP-FRAMES (gc-st S-FRAMES)))
          (s-fr (gc-set S-FRAMES (if (%null? go) (seg-of s SEG-FRAMES) 0)))
          (r
            (if (%null? go)
              (%seg-switch (%add s SEG-UP-SP) (seg-of s SEG-SP) v)
              (%seg-start (%add s SEG-UP-SP) (seg-limit s) go 0)))
          (my-fr (seg-to s SEG-FRAMES (gc-st S-FRAMES)))
          (r-fr (gc-set S-FRAMES (seg-of s SEG-UP-FRAMES)))
          (f (seg-to s SEG-TRY (gc-st S-TRY)))
          (g (gc-set S-TRY mine))
          (h (gc-set S-SEG (seg-of s SEG-NEXT)))
          (i (gc-set-at S-ASKED up)))
      (if (%eq (seg-of s SEG-WAITS) 1)
        (let ((w (seg-to s SEG-WAITS 0)) (to (seg-given)) (empty (gc-set S-GIVEN 0)))
          (if (%ptr? to) (to (seg-held s)) 0))
        (let ((n (seg-to s SEG-NEXT (gc-st S-SEG-FREE)))
              (m (gc-set S-SEG-FREE s))
              (p (gc-set S-SPENT (gc-larger 0 (%sub (gc-st S-SPENT) SEG-TOUCH)))))
          r)))))
;; What a waiting segment is held by: its name, 0 once it went on.
(os.seg-suspend
  (fn (go)
    (let ((s (seg-now))
          (k (%alloc 1))
          (a (%addr k))
          (b (os-kind! a K-KONT))
          (c (%poke (%add a 8) s))
          (e (%poke (gc-at S-GIVEN) go))
          (f (%poke (%add s SEG-HELD) k))
          (g (seg-to s SEG-WAITS 1))
          (h (seg-to s SEG-KONT a))
          (i (seg-to s SEG-GCS (gc-st S-GCS)))
          (j
            (if (%eq (seg-of s SEG-LATE) 0)
              (let ((l (seg-to s SEG-LATE (%add (gc-st S-SEG-LATE) 1)))) (gc-set S-SEG-LATE s))
              0)))
      (%seg-switch (%add s SEG-SP) (seg-of s SEG-UP-SP) 0))))
(os.seg-resume
  (fn (k v)
    (let ((a (%addr k)) (s (%word (%add a 8))))
      (if (%eq s 0)
        (os-die (quote "a continuation was resumed twice"))
        (let ((b (seg-to s SEG-KONT 0)) (c (%poke (%add a 8) 0))) (seg-in s v (quote ())))))))
;; F runs with V as what %seg-ask gives, and an exit in it ends here. The words of a try: what was asked before, the try
;; outside it and its stack pointer.
(os.seg-mark
  (fn (v f)
    (let ((at (gc-st S-ASKED))
          (old (%seg-ask))
          (m (%alloc 3))
          (up (gc-st S-TRY))
          (a (%store m 0 old))
          (b (%store m 1 up))
          (c (%poke at v))
          (d (gc-set S-TRY (%addr m)))
          (p (%add (%addr m) (%shl TRY-SP 3)))
          (r (%seg-start p 0 f 0))
          (e (gc-set S-TRY up))
          (g (%poke at (%load m 0))))
      r)))
(os.seg-exit
  (fn (g)
    (let ((r (g (quote ()))) (m (gc-st S-TRY)))
      (if (%eq m 0) (seg-leave (seg-now) r) (seg-ends (gc-at S-SPARE) (seg-of m (%shl TRY-SP 3)) r)))))
;; A segment counts as memory taken from its start until it ends by itself, so dropped ones bring the next collection
;; nearer.
(seg-new
  (fn ()
    (let ((a (gc-set S-SPENT (%add (gc-st S-SPENT) SEG-TOUCH)))
          (b (if (%eq (gc-st S-SEG-FREE) 0) (if (%eq (gc-st S-SEG-LATE) 0) 0 (seg-swept)) 0))
          (s (gc-st S-SEG-FREE)))
      (seg-blank
        (if (if (%eq s 0) 0 (%eq (seg-of s SEG-SIZE) (seg-bytes)))
          (let ((n (gc-set S-SEG-FREE (seg-of s SEG-NEXT)))) s)
          (seg-made 0))))))
(seg-blank (fn (s) (let ((a (seg-to s SEG-TRY 0)) (b (seg-to s SEG-KONT 0)) (c (seg-to s SEG-WAITS 0))) s)))
;; With no addresses left for a stack everything is collected once, and the stacks of dead continuations are used again.
(seg-made
  (fn (again)
    (let ((n (seg-bytes)))
      (let ((p (os-map 0 n 3)))
        (if (%lt 0 p)
          (let ((a (os-shut p SEG-PAGE)) (s (%add p (%sub n 16)))) (let ((z (seg-to s SEG-SIZE n))) s))
          (if (if (%eq COLLECTS 0) #f (%eq again 0))
            (let ((a (gc-set S-MINORS 0))
                  (b (gc-set S-SPENT (gc-st S-BUDGET)))
                  (c (heap-refill SEG-TOUCH))
                  (d (seg-swept))
                  (s (gc-st S-SEG-FREE)))
              (if (%eq s 0) (seg-made 1) (let ((n (gc-set S-SEG-FREE (seg-of s SEG-NEXT)))) s)))
            (let ((h (seg-hook)) (r (if (%ptr? h) (h (quote ())) 0)))
              (os-die (quote "cannot map a stack segment")))))))))
(seg-hook (fn () (%peek (gc-at S-OVERFLOW))))
(seg-given (fn () (%peek (gc-at S-GIVEN))))
(seg-held (fn (s) (%peek (%add s SEG-HELD))))
(seg-types
  (quote ((sig seg-hook (-> () (or float (-> (nil) HeapWord))))
          (sig seg-given (-> () (or float (-> (HeapWord) HeapWord))))
          (sig seg-held (-> (int) HeapWord)))))
(os-map
  (fn (at n how)
    (let ((s (%poke (gc-at S-SIXTH) (%block-at 0 0))))
      (%syscall SYS-MMAP at n how (if (%eq at 0) MMAP-ANY MMAP-HERE) -1))))
(os-guard (fn (at n how) (%syscall SYS-MPROTECT at n how 0 0)))
(os-shut (fn (at n) (os-guard at n 0)))
;; A segment that waits is dead when a collection since then did not mark what holds it: nothing can go on in it.
(seg-swept
  (fn ()
    (let ((n (gc-st S-GCS)))
      (if (%eq (gc-st S-SWEPT) n)
        0
        (let ((a (gc-set S-SWEPT n)) (s (gc-st S-SEG-LATE)) (b (gc-set S-SEG-LATE 0)))
          (seg-sweep s n (gc-st S-EPOCH)))))))
(seg-sweep
  (fn (s n e)
    (if (%eq s 0)
      0
      (let ((next (%sub (seg-of s SEG-LATE) 1))
            (k (seg-of s SEG-KONT))
            (dead (if (%eq k 0) 1 (if (%lt (seg-of s SEG-GCS) n) (if (%eq (%shr (%word k) HDR-MARK-SHIFT) e) 0 1) 0)))
            (a
              (if dead
                (let ((b (seg-to s SEG-LATE 0)))
                  (if (%eq k 0)
                    0
                    (let ((c (seg-to s SEG-KONT 0)) (d (seg-to s SEG-NEXT (gc-st S-SEG-FREE)))) (gc-set S-SEG-FREE s))))
                (let ((b (seg-to s SEG-LATE (%add (gc-st S-SEG-LATE) 1)))) (gc-set S-SEG-LATE s)))))
        (seg-sweep next n e)))))
;; The first segment sets the handler for a write to a guard: it runs on a stack of its own.
(os-sig-ignore
  (fn (sig)
    (if (%eq TARGET-OS OS-MAC)
      (let ((f (os-c-named (quote "sigaction"))))
        (if (%lt 0 f)
          (let ((act (os.bytes-new 16)) (w (%put64 act 0 1)))
            (os-c f (os-ready (%cons sig (%cons act (%cons 0 (quote ())))))))
          -1))
      (let ((act (os.bytes-new 32)) (w (%put64 act 0 1))) (%syscall SYS-SIGACTION sig (os-text act) 0 8 0)))))
(seg-guard
  (fn ()
    (let ((alt (os-map 0 SEG-PAGE 3))
          (a (gc-set S-ALT alt))
          (st (os.bytes-new 24))
          (b (%put64 st 0 alt))
          (c (%put64 st (if (%eq TARGET-OS OS-MAC) 8 16) SEG-PAGE))
          (d (%syscall SYS-SIGALTSTACK (os-text st) 0 0 0 0)))
      (if (%eq TARGET-OS OS-MAC)
        (let ((f (os-c-named (quote "sigaction")))
              (sa (os.bytes-new 16))
              (e (%put64 sa 0 (%sig-enter)))
              (g (%put32 sa 12 81)))
          (if (%lt 0 f)
            (let ((s1 (os-c f (os-ready (%cons 10 (%cons sa (%cons 0 (quote ()))))))))
              (os-c f (os-ready (%cons 11 (%cons sa (%cons 0 (quote ())))))))
            -1))
        (let ((sa (os.bytes-new 32))
              (e (%put64 sa 0 (%sig-enter)))
              (f (%put64 sa 8 1275068420))
              (g (%put64 sa 16 (%sig-back))))
          (%syscall SYS-SIGACTION 11 (os-text sa) 0 8 0))))))
;; A collection that began at the end of the stack finishes in the guard's room: no handler ever sees a heap in the
;; middle of one.
(seg-room (fn (stack how) (let ((r (os-guard (%add stack 16384) 49152 how))) (gc-set S-ROOM (if (%eq how 0) 0 stack)))))
(seg-room-shut (fn () (let ((s (gc-st S-ROOM))) (if (%eq s 0) 0 (seg-room s 0)))))
(os-stack-room?
  (fn ()
    (if (%eq (gc-st S-ROOM) 0)
      (let ((s (gc-st S-SEG))) (if (%eq s 0) #t (%le (%add (seg-stack s) (%add SEG-PAGE SEG-ROOM)) (%here))))
      #f)))
(seg-overflow
  (fn (u)
    (let ((z (%poke (gc-at S-SPARE) (%block-at 0 0)))
          (at (gc-st S-FAULT-AT))
          (s (gc-st S-SEG))
          (h (seg-hook))
          (stack (seg-stack s)))
      (if (if (%eq s 0) 1 (if (%lt at stack) 1 (%le (%add stack SEG-PAGE) at)))
        (os-dies (quote "segmentation fault"))
        (if (%ptr? h)
          (if (if (%eq (gc-st S-IN-REFILL) 1) (if (%eq (gc-st S-ROOM) 0) (%le (%add stack 16384) at) 0) 0)
            (seg-room stack 3)
            (let ((a (seg-room-shut)) (m (seg-try-in s (gc-st S-TRY))) (d (seg-gone)))
              (if (%eq m 0)
                (seg-again s)
                (seg-goes-on (%and (%sub (seg-of m (%shl TRY-SP 3)) 256) -16) (%add (seg-of m (%shl TRY-SP 3)) 56)))))
          (os-dies (quote "stack overflow")))))))
;; The innermost try with room for the handler above it. One too near the end of the stack is closed and the next one
;; takes the error, and so is one whose own start overflowed.
(seg-try-in
  (fn (s m)
    (if (%eq m 0)
      0
      (if (%lt (seg-of m (%shl TRY-SP 3)) (%add (seg-stack s) (%add SEG-PAGE SEG-ROOM)))
        (let ((_ (%move s (%add m (%shl TRY-OLD 3)) 8)) (up (seg-of m (%shl TRY-UP 3))) (b (gc-set S-TRY up)))
          (seg-try-in s up))
        m))))
;; What only the calls that overflowed held is garbage now: a full collection is due, and the next room asked for runs
;; it.
(seg-gone (fn () (let ((all (gc-set S-MINORS 0)) (due (gc-set S-SPENT (gc-st S-BUDGET)))) (gc-set S-LOOK 0))))
;; The body that overflowed is gone: the pages it used are given back, and the handler takes its place.
(seg-again
  (fn (s)
    (let ((stack (%add (seg-stack s) SEG-PAGE))
          (a (%madvise stack (%sub (%add s 16) (%add stack SEG-PAGE)) ADVISE-GIVE)))
      (seg-goes-on (seg-limit s) 0))))
;; The signal's way back goes to the handler and not to the call that overflowed: on ARM by the two words that its
;; signal code reads, on x86-64 by leaving the signal's own stack.
(seg-goes-on
  (fn (sp frame)
    (if (%eq TARGET-ARCH ARCH-ARM64)
      (let ((w (%poke (gc-at S-RESULT) seg-hooked)) (to (%poke (gc-at S-SPARE) (%block-at 0 sp)))) frame)
      (%seg-start (gc-at S-SPARE) sp seg-hooked frame))))
(seg-hooked (fn (u) (let ((h (seg-hook)) (r (if (%ptr? h) (h (quote ())) 0))) (seg-leave (gc-st S-SEG) r))))
;; Printed code comes into the running process as (DATA CODES CODE ...): its table of literals, the entries of it that
;; hold a function's place, and the code, made for the next address for a table and the next one for code.
;; The table lies past the program's own words, where the collector does not look, and what it names is set down behind
;; it: so what a unit adds is one piece of code and one of literals, and a copy of the program can make both.
;; Equal texts are one, those a program keeps before all others: names are compared by address first.
(TEXT-ROWS 512)
(OS-PAGE PAGE-SIZE)
(HEAD-WORDS 11)
(HEAD-TABLE 8)
(HEAD-CODE 16)
(HEAD-STATICS 24)
(HEAD-OPS 32)
(HEAD-CODE-AT 40)
(HEAD-STATICS-AT 48)
(HEAD-KEY 56)
(HEAD-HEAP 64)
(HEAD-LINES 72)
(HEAD-START 80)
(os-paged (fn (n) (%and (%add n (%sub OS-PAGE 1)) (%sub 0 OS-PAGE))))
;; The text a program keeps that is equal to T, or else what MAKE gives for T, which is kept from now on.
(os.sys-keep (fn (t) (os-named t (fn (x) x))))
(os-table (fn () (%peek (gc-at S-TEXTS))))
(os-texts-kept
  (fn () (let ((t (os-table))) (if (%null? t) (let ((b (%alloc TEXT-ROWS)) (z (%poke (gc-at S-TEXTS) b))) b) t))))
(os-rest-in (fn () (%peek (gc-at S-REST))))
(os-header (fn () (%peek (gc-at S-HEADER))))
(os-kept-types
  (quote ((sig os.sys-args (-> () (seq sym)))
          (sig os-rest-in (-> () (or nil (block int int int int))))
          (sig os-header (-> () sym))
          (sig os-text-at (-> (int) sym))
          (sig os-table (-> () (or nil (block (rest (or (lits 0) sym (pair sym (seq sym))))))))
          (sig os-self-path (-> () sym))
          (sig os-env-list (-> () (seq sym)))
          (sig os-cwd (-> () sym))
          (sig os-sig-ignore (-> (int) int))
          (sig os-map-code (-> (int int int int) int))
          (sig os-c-named (-> (sym) int))
          (sig os-stack-room? (-> () truth)))))
(os-named
  (fn (t make)
    (let ((b (os-texts-kept))
          (h (%and (%hash t) (%sub TEXT-ROWS 1)))
          (all (%load b h))
          (row (if (%ptr? all) (if (%eq? (%kind all) (quote sym)) (%cons all (quote ())) all) (quote ())))
          (was (os-named-in row t)))
      (if (%null? was) (let ((x (make t)) (z (%store b h (if (%null? row) x (%cons x row))))) x) was))))
(os-named-in (fn (row t) (if (%null? row) row (if (%eq? (%car row) t) (%car row) (os-named-in (%cdr row) t)))))
(os-literals
  (fn (xs at) (if (%null? xs) at (let ((z (%poke at (os-literal (%car xs))))) (os-literals (%cdr xs) (%add at 8))))))
(os-literal
  (fn (x)
    (if (if (%ptr? x) (if (%lt (%addr x) (%state)) 1 (%le (%add (%state) STATIC-RESERVE) (%addr x))) 0)
      (let ((kind (%and (%word (%addr x)) 255)))
        (if (%eq kind K-STR)
          (os-own-text (os-named x os-text-down))
          (if (%eq kind K-PAIR)
            (let ((at (os-set-down x))
                  (a (%poke (%add at 8) (os-literal (%car x))))
                  (d (%poke (%add at 16) (os-literal (%cdr x)))))
              (%block-at K-PAIR at))
            (if (%eq kind K-INT64)
              (let ((at (os-set-down x)) (_ (%move (%add at 8) (%add (%addr x) 8) 8))) (%block-at K-INT64 at))
              (os-die (quote "a literal is no data"))))))
      x)))
;; The program's own text, whose place stands before a copy of it that the program shares.
(os-own-text
  (fn (t)
    (let ((at (%addr t))
          (own
            (if (if (%le (%state) at) (%lt at (%add (%state) STATIC-RESERVE)) 0)
              1
              (if (%le (gc-st S-HEAP-LO) at) (%lt at (gc-st S-HEAP-HI)) 0)))
          (from (if own 0 (%word (%sub at 8)))))
      (if (%eq from 0) t (%block-at K-STR from)))))
(os-text-down
  (fn (x)
    (let ((at (os-set-down x))
          (c (os-words (%add (%addr x) 8) (%add at 8) (%add (%addr x) (%shl (%add 1 (os-block-size x)) 3)))))
      (os-text-at at))))
(os-text-at (fn (at) (%block-at K-STR at)))
(os-block-size (fn (x) (%and (%shr (%word (%addr x)) HDR-SIZE-SHIFT) HDR-SIZE-MASK)))
;; The place for a copy of X past the literals there are, with its head.
(os-set-down
  (fn (x)
    (let ((at (gc-st S-STATICS))
          (n (os-block-size x))
          (end (%add at (%shl (%add n 1) 3)))
          (full
            (if (%lt (%add (%state) STATIC-RESERVE) end) (os-die (quote "the literals overflow the static region")) 0))
          (a (gc-set S-STATICS end)))
      (let ((h (%poke at (%block-at 0 (%or (%shl n HDR-SIZE-SHIFT) (%and (%word (%addr x)) 255)))))) at))))
(os-entries-in
  (fn (xs table code)
    (if (%null? xs)
      0
      (let ((r (%car xs))
            (p (%add table (%shl (%add (%car r) 1) 3)))
            (h (%poke p (%block-at 0 (%or (%shl 1 HDR-SIZE-SHIFT) K-CLO))))
            (c (%poke (%add p 8) (%block-at 0 (%add code (%car (%cdr r)))))))
        (os-entries-in (%cdr xs) table code)))))
;; The code of a unit holds a literal itself, as a whole word: its place says 2 more than where the word lies.
(os-words-in
  (fn (xs code)
    (if (%null? xs)
      0
      (let ((r (%car xs)) (_ (%move (%add code (%car r)) (%sub (%cdr r) 2) 8))) (os-words-in (%cdr xs) code)))))
(os-map-file
  (fn (at n how flags fd from)
    (let ((s (%poke (gc-at S-SIXTH) (%block-at 0 from)))
          (p (%syscall SYS-MMAP at (os-paged n) how flags fd))
          (z (%poke (gc-at S-SIXTH) (%block-at 0 0))))
      (if (%eq p at) p (os-die (quote "cannot map the image"))))))
;; The places of what Rust still serves stand at the start of every piece of code, as the running image has them.
(os-icache-flush
  (fn (at n)
    (if (%eq TARGET-OS OS-MAC)
      (let ((f (os-c-named (quote "sys_icache_invalidate"))))
        (if (%lt 0 f) (os-c f (os-ready (%cons at (%cons n (quote ()))))) 0))
      0)))
(os-map-code-rw (fn (at n fd from) (os-map-file at n 3 (if (%eq TARGET-OS OS-MAC) 18 1048578) fd from)))
(os-map-code
  (fn (at n fd from)
    (if (%eq TARGET-OS OS-MAC)
      (let ((p (os-map-code-rw at n fd from)) (g (os-guard at (os-paged n) 5)))
        (if (%eq g 0) p (os-die (quote "cannot protect the code"))))
      (os-map-file at n 5 1048578 fd from))))
(os-served
  (fn (code) (let ((mine (%get64 (os-header) HEAD-CODE-AT))) (os-words (%add mine 16) (%add code 16) (%add mine 144)))))
(os-runs-head (fn (at n k) (let ((r (os-guard at (os-paged n) 5)) (f (os-icache-flush at k))) r)))
(os-runs (fn (at n) (os-runs-head at n n)))
(os.sys-emit
  (fn (low)
    (let ((data (%car low))
          (more (%cdr low))
          (text (%car (%cdr more)))
          (n (%byte-len text))
          (code (gc-st S-CODE))
          (table (gc-st S-STATICS))
          (size (os-count data 0))
          (names (os-texts-kept))
          (h (%poke table (%block-at 0 (%or (%shl size HDR-SIZE-SHIFT) K-BLOCK))))
          (a (gc-set S-STATICS (%add table (%shl (%add size 1) 3))))
          (l (os-literals data (%add table 8)))
          (c (os-entries-in (%car more) table code))
          (at (os-map code (os-paged n) 3))
          (ok (if (%eq at code) 0 (os-die (quote "cannot map the code"))))
          (d (os-words (os-text text) code (%add (os-text text) n)))
          (t (os-served code))
          (e (os-words-in (%car (%cdr (%cdr (%cdr (%cdr more))))) code))
          (g (os-runs code n))
          (i (gc-set S-CODE (os-paged (%add code n)))))
      (%add code (%get32 text 0)))))
(os.sys-enter (fn (at) (%enter at)))
;; Where the image stands that a linked program is in: a file from its start, or a pack from one of its images on.
(os-size-at
  (fn (fd at)
    (let ((h (os-part-of fd at (%shl HEAD-WORDS 3))))
      (%add OS-PAGE
        (%add (os-paged (%get64 h HEAD-CODE))
          (%add (os-paged (%get64 h HEAD-STATICS))
            (%add (os-paged (%get64 h HEAD-HEAP)) (os-paged (%get64 h HEAD-LINES)))))))))
;; A pack holds an image once: where the same one belongs again stands a page that says where it is.
(PACK-REFER 5928223477391377233)
(os-referred (fn (fd at) (let ((h (os-part-of fd at 16))) (if (%eq (%get64 h 0) PACK-REFER) (%get64 h 8) at))))
(os-next-in
  (fn (rest p)
    (let ((at (%load rest 1)) (next (if (%eq (%byte-len p) 0) at (%add at (os-size-at (%load rest 0) at)))))
      (if (%lt next (%load rest 3)) (os-referred (%load rest 0) next) -1))))
;; A program that was linked to the running image: the file at P, or the image that follows the running one (no name) or
;; follows that (+), or nil when none does. Its key is the running one's, with 1 more for a program and 2 for a
;; compiler.
;; It is mapped here and starts when the function given back is called: what never starts takes no memory.
(os.sys-link
  (fn (p)
    (let ((own (if (%eq (%byte-len p) 0) 1 (%eq? p (quote "+"))))
          (rest (if own (os-rest-in) (quote ())))
          (at (if own (if (%null? rest) -1 (os-next-in rest p)) 0))
          (fd (if own (if (%null? rest) -1 (if (%lt at 0) -1 (%load rest 0))) (os-file p TO-READ)))
          (step (if own (if (%null? rest) 0 (%load rest 2)) 1)))
      (if (%lt fd 0)
        (if own (quote ()) (os-die (os.symbytes (%cons p (%cons (quote ": ") (%cons (os-error fd) (quote ())))))))
        (let ((head (os-part-of fd at (%shl HEAD-WORDS 3)))
              (mine (os-header))
              (code (%get64 head HEAD-CODE-AT))
              (codes (%get64 head HEAD-CODE))
              (st (%get64 head HEAD-STATICS-AT))
              (sts (%get64 head HEAD-STATICS))
              (same (if (%eq (%get64 head 0) (%get64 mine 0)) (%eq (%get64 head HEAD-OPS) (%get64 mine HEAD-OPS)) 0))
              (y (if same 0 (os-die (quote "the image was built for another quench"))))
              (fits (%eq (%add (%get64 mine HEAD-KEY) step) (%get64 head HEAD-KEY)))
              (x (if fits 0 (os-die (quote "the program was linked to another runtime"))))
              (a (os-map-code-rw code codes fd (%add at OS-PAGE)))
              (ma (%syscall SYS-MADVISE code (os-paged codes) 1 0 0))
              (t (os-served code))
              (c (os-runs-head code codes 144))
              (b (os-map-file st sts 3 18 fd (%add at (%add OS-PAGE (os-paged codes)))))
              (mb (%syscall SYS-MADVISE st (os-paged sts) 1 0 0))
              (e (gc-set S-CODE (os-paged (%add code codes))))
              (f (gc-set S-STATICS (os-paged (%add st sts))))
              (g (if own 0 (os-close fd)))
              (main (%add code (%and (%word code) OS-LOW))))
          (fn () (%enter main)))))))
;; Another program: call -2 starts (FILE WORDS), each word with a 0 at its end, and gives its number, or -errno when no
;; such file is on the path.
(SYS-FORK (if (%eq TARGET-OS OS-MAC) 2 (if (%eq TARGET-ARCH ARCH-ARM64) 220 57)))
(SYS-ACCESS (if (%eq TARGET-OS OS-MAC) 33 (if (%eq TARGET-ARCH ARCH-ARM64) 48 269)))
(os-environ
  (fn ()
    (if (%eq TARGET-OS OS-MAC)
      (let ((arr (os-env-arr))) (if (%eq arr 0) (quote ()) (os-env-z arr 0)))
      (let ((all (os.sys-read (quote "/proc/self/environ"))))
        (if (%null? all) (quote ()) (os-parts all (quote-zero) 0))))))
;; The parts of T between marks, each as its place in T.
(os-parts
  (fn (t mark at)
    (if (%lt at (%byte-len t))
      (let ((e (os.find t mark at)) (next (if (%lt e 0) (%byte-len t) (%add e 1))))
        (%cons (%cons t at) (os-parts t mark next)))
      (quote ()))))
(os-can-run?
  (fn (p)
    (if (%eq TARGET-OS OS-MAC)
      (%eq (%syscall SYS-ACCESS (os-text p) 1 0 0 0) 0)
      (%eq (%syscall SYS-ACCESS HERE (os-text p) 1 0 0) 0))))
(os-searched
  (fn (exe search at)
    (if (%lt at (%byte-len search))
      (let ((e (os.find search (quote ":") at))
            (end (if (%lt e 0) (%byte-len search) e))
            (p (os-path (os.symbytes (%cons (%slice search at end) (%cons (quote "/") (%cons exe (quote ()))))))))
        (if (os-can-run? p) p (os-searched exe search (%add end 1))))
      (quote ()))))
(os-exe-at (fn (exe search) (if (%lt (os.find exe (quote "/") 0) 0) (os-searched exe search 0) (os-path exe))))
;; The child has what it needs before it starts, and takes no memory.
(os-child
  (fn (path argv env sa act)
    (let ((p
            (if (%eq TARGET-OS OS-MAC)
              (if (%lt 0 sa) (os-c sa (os-ready (%cons 13 (%cons act (%cons 0 (quote ())))))) 0)
              (%syscall SYS-SIGACTION 13 (os-text act) 0 8 0)))
          (r (%syscall SYS-EXEC (os-text path) (os-text argv) (os-text env) 0 0)))
      (os.exit 126))))
(os-started
  (fn (exe words)
    (let ((path (os.sys-env (quote "PATH"))) (at (os-exe-at exe (if (%null? path) (quote "/usr/bin:/bin") path))))
      (if (%null? at)
        -2
        (let ((act (os.bytes-new 32))
              (sa (if (%eq TARGET-OS OS-MAC) (os-c-named (quote "sigaction")) 0))
              (vars (os-environ))
              (e (os-array vars))
              (a (os-array words))
              (env (os-addressed e))
              (argv (os-addressed a))
              (pid
                (if (%eq TARGET-OS OS-MAC)
                  (let ((fk (os-c-named (quote "fork")))) (if (%lt 0 fk) (os-c fk (quote ())) -38))
                  (if (%eq TARGET-ARCH ARCH-ARM64) (%syscall 220 17 0 0 0 0) (%syscall SYS-FORK 0 0 0 0 0)))))
          (if (%eq pid 0)
            (os-child at argv env sa act)
            (if (%lt (%add (os-count vars 0) (os-count words 0)) 0) 0 pid)))))))
