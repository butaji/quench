/* Text placement by static role, so the pages a run touches are one contiguous run. A text
   fault maps 64 KB of the file around it (fault-around): code no run executes must not sit
   between code every run executes. No profile, no training: .text.core holds what every Lua
   run executes, in the order a run reaches it:
   - process start and exit (`.fini` too, which the linker would put after all the text), the C
     library and the Rust runtime under the program (I/O, formatting, allocation, hashing,
     threads and synchronization, their cold paths included);
   - the entry, the loader and compiler, the VM and its heap, numbers, the base library, what
     installing the libraries runs (ql::lib's own helpers, the random seed), and ql's cold paths
     (`.text.unlikely.`), which a collection or a cache miss runs.
   The linker's own .text follows: the library functions a program calls only when it uses them,
   the rest of std, and the panic machinery (backtrace symbolizer, unwinder).
   Rust symbols are matched by their v0-mangled path (`2ql2vm` is ql::vm; `_2vm` follows a
   back-reference; `_RNvNtCs*_2ql3lib` is a function directly in ql::lib). */
SECTIONS
{
  .text.core :
  {
    KEEP(*(SORT_NONE(.fini)))
    *crt1.o(.text .text.*) *crti.o(.text .text.*) *libc.a:*(.text .text.*)
    *(.text._R*3std2rt* .text._R*3std3sys* .text._R*3std2io* .text._R*5alloc2io* .text._R*3std4sync*)
    *(.text._R*3std6thread* .text._R*3std4time* .text._R*3std2fs*)
    *(.text.unlikely._R*3std3sys* .text.unlikely._R*3std4sync* .text.unlikely._R*3std6thread*)
    *(.text._R*4core3fmt* .text._R*4core3str* .text._R*4core3ptr* .text._R*5alloc* .text._R*9hashbrown*)
    *(.text._R*3std4hash* .text._R*4core4hash* .text.__rust* .text._R*7___rustc*)
    *(.text._R*10quench_exp* .text.main)
    *(.text._R*2ql3lua* .text._R*_3lua* .text._R*2ql2qc* .text._R*_2qc*)
    *(.text._R*2ql2vm* .text._R*_2vm*)
    *(.text._R*2ql4heap* .text._R*_4heap* .text._R*2ql5value* .text._R*2ql5proto* .text._R*2ql4tree*)
    *(.text._R*2ql3num* .text._R*2ql3lib4base* .text._R*_3lib4base*)
    *(.text._RNvNtCs*_2ql3lib* .text._R*2ql3lib6random*)
    *(.text.unlikely._R*2ql* .text.unlikely._R*5alloc*)
  }
}
INSERT BEFORE .text;
