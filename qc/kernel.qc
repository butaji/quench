; kernel.qc: the kernel, one table of the Rust natives QuenchCode calls by name. A row is
;   (NAME RUST-PATH (ARG-TYPE...) (RET-TYPE...) (EFFECT...))
; NAME is the name the sources spell (`global-get`); RUST-PATH the native's Rust function. The
; kernel is one slice of the VM's values, indexed by row: the compiler resolves a kernel name to its
; row at compile time (`kernel-index`, qc-emit.qc) and emits GetKernel, so no name is looked up at
; run time and no native is registered as a global. The Rust table `src/qc/kernel_gen.rs` is
; printed from these rows by `rust-kernel` (`qx gen`), and the import table takes its rows.
;
; Types: val (a Value), int, str (a string), fn (a function), vals (the values of a call's
; arguments or results, from the one the row names). Effects: globals (reads or writes the
; globals by name), escapes (ends a call by its token), raises (throws its values), pure.

(define KERNEL-ROWS (list
  (list "global-get" "crate::qc::mixrt::global_get" (list "str") (list "val") (list "globals"))
  (list "global-set!" "crate::qc::mixrt::global_set" (list "str" "val") (list) (list "globals"))
  (list "with-return" "crate::qc::mixrt::with_escape" (list "fn") (list "vals") (list "escapes"))
  (list "with-break" "crate::qc::mixrt::with_escape" (list "fn") (list "vals") (list "escapes"))
  (list "with-goto" "crate::qc::mixrt::with_escape" (list "fn") (list "vals") (list "escapes"))
  (list "throw" "crate::qc::mixrt::throw" (list "val" "vals") (list) (list "raises"))
  (list "va%count" "crate::qc::varargs::count" (list) (list "int") (list "pure"))
  (list "va%get" "crate::qc::varargs::get" (list "int" "vals") (list "val") (list "pure"))
  (list "va%from" "crate::qc::varargs::from" (list "int" "vals") (list "vals") (list "pure"))
  (list "stdlib" "crate::qc::native::stdlib::call_native" (list "fn" "vals") (list "val") (list "calls"))
  (list "luagen" "crate::qc::native::luagen::call_native" (list "fn" "vals") (list "val") (list "calls"))
  (list "emit" "crate::qc::native::emit::call_native" (list "fn" "vals") (list "val") (list "calls"))))

; The row NAME's index (0-based): nil when no row has the name.
(define (kernel-index name) (kernel-find KERNEL-ROWS name 1))
(define (kernel-find rows name i)
  (cond ((> i (len rows)) nil)
        ((= (get (get rows i) 1) name) (- i 1))
        (else (kernel-find rows name (+ i 1)))))

; The text of src/qc/kernel_gen.rs: each row's name and Rust function, in row order.
(define (kernel-rust-lines rows i acc)
  (if (> i (len rows))
      acc
      (kernel-rust-lines rows (+ i 1)
        (.. acc (.. "    (\"" (.. (get (get rows i) 1) (.. "\", " (.. (get (get rows i) 2) "),\n"))))))))

(define (rust-kernel)
  (.. "use crate::vm::NativeFn;\n\npub const ROWS: &[(&str, NativeFn)] = &[\n"
      (.. (kernel-rust-lines KERNEL-ROWS 1 "") "];\n")))
