# Import experimental QC at build time

Run `tools/qc-import/test.sh` in a Linux x86-64 checkout with the ordinary
minimal `target/qx` already built. Set `QX` to use another minimal compiler.
The check needs Python 3.10+, stable Rust and Cargo, git, patch, tar, sed,
coreutils and the pinned experimental commit in the local repository.
If necessary run `git fetch origin v2-experimental`. Cargo needs its locked
dependencies available locally or through the registry.

The check extracts the revision in `build.sh` into a temporary directory.
It patches the Rust seed's quotation reader and unaligned word access,
then adds an extraction entry point. The upstream Surface expander handles
declarations, matching, binding and case syntax. `lower.py` follows calls,
specializes known function arguments and emits ordinary minimal QC.
`probe.py probe file.exp` reports which selected roots lower independently.
An unsupported dependency stops emission with the path to that dependency.
QX compiles the generated QC and its bounded runtime into Quench. The importer runs only at build time.

## Reusing a prepared checkout

For shorter jobs use a new directory in the first command. Each later job
uses that same directory and verifies the SHA-256 manifest for the patched
seed, compiler executable, extracted sources and extraction recipe. The
prepared copy remains for reuse. Temporary minimal QC files are removed.

```sh
tools/qc-import/test.sh prepare /tmp/experimental-qc
tools/qc-import/test.sh roots /tmp/experimental-qc
tools/qc-import/test.sh lexer /tmp/experimental-qc
tools/qc-import/test.sh parser /tmp/experimental-qc
SYNTAX_CLI=/tmp/parser tools/qc-import/test.sh cli /tmp/experimental-qc
tools/qc-import/test.sh inventory /tmp/experimental-qc
```

## Optional allocation layout proof

After preparing the checkout, run the following two steps separately.

```sh
tools/qc-import/test.sh expand /tmp/experimental-qc
tools/qc-import/test.sh layouts /tmp/experimental-qc
```

The second step uses a temporary Surface overlay. Each fixed constructor
retains its source binding and declared physical slots through expansion,
renaming and lowering. The verifier checks the generated initialization,
packs candidate reference masks into 16-bit words and rejects mismatches
or unsupported layouts. A union slot is marked if any alternative can
hold a reference. The mask alone cannot establish that a particular
value in that slot is live. Removing only these annotations must reproduce
every byte of the ordinary `full.qc`. The stage prints the counts and owners
of explicit `%alloc` sites that have no declaration. These remain opaque.
A site count measures syntax in emitted QC, not runtime allocations or
live bytes. It also excludes storage obtained via copy, growth and raw
memory adapters. The check installs no runtime tracing or GC hooks.

For allocations outside the generated constructors, run
`tools/qc-import/test.sh manual /tmp/experimental-qc` after `expand`.
This repeats the byte comparison and joins explicit allocations to
Surface's `made` declarations. It checks fixed prefix sizes and writes,
the shared object head initializer and inline slot base, and environment
offsets. Empty vectors and direct vector results are counted separately.
In its output, N means a scalar, R a possible reference with no integer
alternative, U a union of integer and possible reference, and * a repeated
tail. These are declaration and initialization checks only. Later writes,
scalar encodings and raw aliases still need proof. Delegated initializers,
weak tables and producers without declarations remain unverified.

## Native checks

* The isolated `roots` stage traces real lexer objects, imported globals,
  interned symbols and QX value stacks. Surface resolves the declared field
  and signature types. The probe checks live reference parameters at native
  call boundaries and typed results across a collection. Integer/reference
  unions such as WeakItem, packed arguments and unresolved signatures stay
  outside the typed ABI. The emitted body count describes static coverage
  of this probe only. It also exercises a nonmoving
  collector on these closed graphs. The probe imports WeakBody operations
  and the experimental weak-entry predicate. It checks ephemeron chains,
  weak references, caches, live typed results, dead handles and reuse of
  the dead suffix. Interior holes are coalesced but remain unavailable
  for allocation. Unknown strong layouts, malformed weak references and
  suspended activations abort collection before changing guest objects.
  Complete stack and object layouts for arbitrary scripts remain unproven.
  The check leaves the production runtime and its `$262.gc()` behavior unchanged.

* All 102 explicit lexer definitions, the shared UTF and calendar functions
  and token accessors are selected for lowering. The driver compares 80
  tokens across nine streams with the upstream walker, including lexical
  goals for templates and regular expressions. It checks invalid input,
  numeric conversions and 1.8 million calendar round trips.
* The complete `js-parse-whole` entry reaches 1,416 upstream bindings.
  Twelve native syntax trees are compared structurally with the walker,
  including script and module goals. Three invalid scripts check diagnostics.
* For one expression statement, the imported `numeric?`, `num-ex` and
  `num-closed-value` evaluate closed arithmetic from the parsed tree.
  Tests cover precedence, division, signs, binary and hexadecimal literals
  and rejection of open expressions and multiple statements.
* The small test form in `closures.exp` chooses between `js-add-num` and
  `js-mul-num` at runtime. Imported `cx-bin` calls two escaping `cx-const`
  closures and the selected operation via minimal's function table.
  Calls check the closure tag and arity. Excess arguments travel in an immutable
  pair chain. The syntax check rejects resumable shifts during lowering.

## Syntax-only CLI

Set `SYNTAX_CLI` to an absolute output path to retain a parser executable.

```sh
SYNTAX_CLI=/tmp/parser tools/qc-import/test.sh
echo 'let [,a] = [1,2];' | /tmp/parser script
echo 'export const x = 4;' | /tmp/parser module
TEST262=/tmp/t262 python3 -B tools/qc-import/syntax.py /tmp/parser --shard 1/20 > shard.csv
```

Each invocation parses one script or module on standard input. Exit 0
means acceptance. Exit 2 carries a parser diagnostic on standard error.
Other exits are distinct failures, including 91 for an invalid runtime
operation, 93 for an input error or over 4 MiB, 94 for arena exhaustion
and 95 for a full symbol table. The census checks parse acceptance and
early errors only. It neither links modules nor executes Test262 tests.

## Native script and module execution

Run `sh tests/run.sh quick` from the repository root to prepare the pinned
frontend, generate `target/js/full.qc` and build the combined executable.
The runtime check verifies the generated inputs and exercises that same
executable.

```sh
tools/qc-import/test.sh runtime target/js
echo 'let n = 40;' > /tmp/pre.js
echo 'console.log(n + 2);' > /tmp/use.js
target/quench --preload /tmp/pre.js /tmp/use.js
echo 'export const n = 40;' > numbers.mjs
echo 'import {n} from "./numbers.mjs"; console.log(n + 2);' > example.mjs
target/quench --module example.mjs
TEST262=/tmp/t262 python3 -B tests/test262.py language/literals/numeric
TEST262=/tmp/t262 python3 -B tests/test262.py --modules --typed-errors language/module-code/ambiguous-export-bindings
```

The interpreter takes `target/quench --js [--preload PRELOAD] [--module] FILE ARGS..`. Preloads are scripts
parsed separately and run in the same realm. Each file is limited to
4 MiB. The CLI reserves 254 MiB of virtual arena space. Modules run via
the upstream `js-module` entry with all builtins because dependencies
can use names missing from the entry tree. Module reads stay beneath the
working directory. Linux uses `openat2` with `RESOLVE_BENEATH` and
`RESOLVE_NO_SYMLINKS`. Darwin uses `openat` with `O_NOFOLLOW` on each
component, requiring `O_DIRECTORY` for intermediate names. Both check
the open descriptor with `fstat` before reading it. Only relative regular files
ending in .js, .mjs or .json are allowed by default. Explicit text imports
can also load files whose relative path contains no dots. Absolute paths,
symlinks and unresolved parent components are refused. Package lookup
stops reading at the working directory. A missing dependency reaches
the upstream module resolver, so `import()` returns a rejected promise.
For unrecognized extensions the loader uses a confined lookup
(Linux `O_PATH` or Darwin `O_EVTONLY`) to distinguish missing files from unsupported ones without
reading their contents.
The Test262 runner uses the
suite's test directory for module jobs and preserves the original path
and source for self-imports, fixtures and strictness. With `--modules`,
a script declaring the dynamic-import feature instead gets its own
temporary tree, the original relative filename and sibling regular
`*_FIXTURE*` files copied byte for byte. This preserves separate
strict and sloppy script variants. It does not mirror other directories.

The CLI uses the same `shell-install!` as the upstream command line,
including `print` and `printErr`. Shell file reads remain unsupported.
The runner requires exactly one async completion line and rejects
missing, duplicated or failed completions.

Exit 1 reports an unclassified or preload runtime error. Exit 2 identifies
the rejected source. Exits 3 and 4 carry a final diagnostic with source
name, phase (resolution or runtime) and exception class. The runner
requires both the status and exact diagnostic. The `--typed-errors`
and `--modules` switches opt into this protocol and module goal. Each variant is launched with `--js`, including parse negatives and raw tests.

After a script completes normally and jobs drain, a still-unhandled
rejection keeps its stderr diagnostic and gives the CLI exit 5. Only
the host can produce this status. Guest process exit is unsupported.
This is the host notification described by ECMA-262
`HostPromiseRejectionTracker`. It is separate from an abrupt completion
of script evaluation. Following the synchronous completion rule in
Test262's `INTERPRETING.md`, the runner reports these notifications and
counts affected passing variants on stderr. A notification cannot satisfy
a negative expectation. Async tests must complete without any pending
rejection, and modules and failing harness preloads remain errors.
The upstream promise tracker checks for late handlers before reporting.

The importer wraps the upstream `uncaught` call from `js-run-end` to
compare real error prototypes with the active realm's native prototypes
before display formatting. It also snapshots own prototype identities
of global function declarations installed by a successful preload.
This covers errors defined by the harness. Thrown strings, forged names,
unrecognized classes and failures during preload get no typed status.
For modules the first `mod-run-fn` callback marks evaluation. A failure
before that point is classified as resolution. This boundary does not
distinguish late errors from dynamically loaded dependencies after the
entry graph begins evaluation. No phase is inferred from displayed text.

`runtime.py` links the parser and runtime using their expanded bindings.
It renames conflicting parser names and their dependents, imports core
layout and shape definitions plus selected heap and OS helpers, and
emits one ordinary minimal QC `apart` function per lifted body to bound
specialization. The driver uses the upstream `qx/js-names.qc` analysis
on both syntax trees to select builtins. `js-ready` initializes the
realm. Single scripts use `js-script-by`, while preloaded scripts use
the shared lexical table via `js-run-with` and `script-run`. Neither
the experimental seed nor an external JS engine runs in the image.
Unsupported primitives have explicit failure paths in this larger image. There is no experimental JIT or AOT mode.

The execution image retains the first empty block or semicolon in a
statement list, including its effect on directive prologues. Only after
the parser validates that statement does it skip adjacent byte-identical
copies with empty completion and no declarations. The upstream lexer
resumes at the original source offset after the last closing token.
Labels and control-flow bodies use the normal substatement parser.
The standalone syntax parser and tree comparisons keep every node.

## CommonJS and Node API facts

`target/quench --node FILE ARGS..` enters the experimental CommonJS
host in the same image. FILE immediately follows the switch. Ordinary
`.cjs` dispatch stays unchanged. The external Node executable is needed
only for the optional comparison `sh tools/qc-import/node-check.sh target/quench`.

The pinned kernel's `built-in-by` registrations identify module builders.
A `Builtin` declaration in those builders supplies the name, arity,
validators and algorithm. When those QC procedures are known, the importer
binds them in the original method body and submits its local functions to
QX as `def`. This exposes calls and effects to the normal mixer. Unknown
procedures use the normal closure route. No assumptions about a JavaScript
property's value survive lookup. The guest still performs alias and cache
lookups, observes getters and mutations, and throws through the same code.

The comparison covers CommonJS identity and cache changes, JSON, path
operations, local UTF-8 file reads, process arguments, environment and
exit status. This mode exposes the current process environment and confines
file reads to regular files under the working directory, up to 4 MiB per
file. Symlinks and paths containing `..` are excluded. It provides a
subset of the experimental kernel's APIs. Buffer, stdin, writes, child
processes and networking are unavailable. Some argument errors differ
from Node in their code, including path's invalid-string TypeError. The
presence of a module or property alone does not imply host support.

## Continuation boundary

In the pinned runtime, `kernel/lang.qc` implements `raise` by abandoning
the continuation. The importer can use minimal QC catch and throw for
that case. The same file's `yield-out` returns both a value and a live
continuation. For this one-shot protocol, `qc/js/import/switch.qc` reuses
`at-entrance`, `COMING`, the record layout and stack guards from minimal
`qc/lua/threads.qc`. Runtime reset sites get a private guarded stack.
Parser resets remain plain catches. The current dynamic binding travels
with each stack. Resuming consumes a token and completing a computation
unmaps the stack after switching back. Abandoned suspended generators
retain a mapping until process exit. The runtime permits 256 live
stacks of 1 MiB each plus guards, then exits 97. This is not general
multi-shot continuation support. Smoke tests check nested delegation,
throws and cleanup, 300 successive generator completions, promise
rejection and top-level await.

To exercise the full runtime and resolution negative set at the Test262
pin, the companion archive includes the 74 relative paths. From the
repository root, run

```sh
export TEST262=/tmp/t262
xargs -d '\n' python3 -B tests/test262.py --modules --typed-errors -j 2 < test262-typed-paths.txt
python3 -B tests/test_test262.py
```

## Cooperative agents and Atomics

The imported CLI uses the experimental realm, agent scheduler, wait
queues and shared buffers from the pinned QC sources. Agent scripts can
refer to globals missing from the parent syntax tree. The name selector
uses the runtime's `READS-CODE` list to request the full realm in this case.
Suspended workers share the same one-shot stack limits as generators.
No worker processes, OS threads or shared mappings are created.

Pass `--agents` to the runner to enable tests marked `CanBlockIsTrue`
or `CanBlockIsFalse`. The harness configures `$262.agent.setCanBlock`
before includes run. Each test variant starts in a fresh process.
Without that option the runner counts flagged variants as unsupported.
Raw and parse-negative tests never receive a preload. Tests using
`atomicsHelper.js` without a CanBlock flag run with the default policy.

Run each shard separately, replacing `1/6` with the desired shard.

```sh
python3 -B tests/test262.py --modules --typed-errors \
  --agents --shard 1/6 --timeout 6 -j 2 built-ins/Atomics
```

The timer adapter accepts finite waits up to 30 seconds and timer entries
with no file descriptor. Linux uses a monotonic clock and `nanosleep`.
Darwin uses `gettimeofday` and `poll` with zero descriptors, so wall-clock
changes can affect Darwin deadlines.
Other requests exit 96. Keep an outer process timeout for scripts that
loop or schedule repeated waits.

## Optional runtime inventory

The inventory job follows scope-aware references from `js-ready`,
`js-script-by`, `js-loop` and `js-unit`. At the pin it finds 9,145 of
9,174 expanded bindings. It locates 118 outside names in layout, shape,
heap, OS and regex sources and fails on unlocated names. It also probes
the base lowering rules. Runtime linking adds adapters, so the inventory
alone does not measure executable coverage.

Native checks exercise the imported shape tree, including root identity,
slot assignments, child reuse and replacing a property. They also check
nested segment bindings across throws, state and memory access, closure
calls, path restrictions, clocks, process arguments and numeric operations.

For equality between `%kind` and a quoted name, the lowerer compares
the name's bytes directly. Both this comparison and a standalone `%kind`
use the same `rt-kind-name` mapping. Only the standalone operation needs
to intern the resulting symbol. The inventory job checks that both paths
agree for 15 values and 11 names, including unknown names.

## Optional local Intl data

The imported runtime reads CLDR and timezone resources only
when requested. Its unpacked data tree uses the upstream `tests/data-files`
index. This opt-in setup uses curl to fetch timezone rules, English date
formats, CLDR supplemental tables, and English, French, German and Thai number
data at the experimental revision's gitlinks. Run from the checkout after building Quench.

```sh
set -eu
revision=$(sed -n 's/^revision=//p' tools/qc-import/build.sh)
cldr=$(git ls-tree "$revision" tests/cldr | awk '{print $3}')
tz=$(git ls-tree "$revision" tests/tz | awk '{print $3}')
data=$(mktemp -d)
mkdir "$data/tests"
git show "$revision:tests/data-files" > "$data/tests/data-files"
awk '$1 == "tests/tz" ||
     ($1 == "tests/cldr" && ($2 ~ /supplemental\// || $2 ~ /cldr-dates-full\/main\/en\// ||
       $2 ~ /main\/(en|fr|de|th)\/(numbers|currencies)\.json/))' "$data/tests/data-files" |
while read -r folder path; do
    case "$folder" in
        tests/tz) source=eggert/tz/$tz ;;
        tests/cldr) source=unicode-org/cldr-json/$cldr ;;
    esac
    dst="$data/$folder$path"
    mkdir -p "$(dirname "$dst")"
    curl --max-time 10 -fsSL "https://raw.githubusercontent.com/$source$path" -o "$dst"
done
probe=$PWD/tools/qc-import/intl.js
export QC_IMPORT_DATA="$data"
target/quench --js "$probe"
python3 -B tests/test262.py \
  intl402/DateTimeFormat/prototype/formatRange/temporal-objects-format-with-era.js
```

The probe checks decimal and currency formatting, plural rules and
invalid options. For more coverage, use a local experimental checkout
with its data submodules initialized. Set `QC_IMPORT_DATA` to the absolute
path of that checkout, particularly for Test262, which changes directories
for each case. The default is the working directory.
`data-text` accepts only the index and files below `tests/cldr/cldr-json/`,
`tests/ucd/unicodetools/data/` or `tests/tz/`. The same confined reader used
for modules prevents symlink traversal. Resources are limited to 4 MiB each and share the
runtime arena. Missing files and unsupported operations exit 96 with a
diagnostic. Arbitrary host calls are unavailable to imported code.
Module and fixture reads use the same size and regular-file checks under
the working directory, subject to the module rules above.

## Remaining runtime limits

At the pinned revision, the linked QC includes 85 explicit stops for
20 unavailable operations. Most are general host calls. The count is
static and does not predict a number of failing tests.

* Shell file reads, process exit, arbitrary system calls, sockets,
  worker processes and executable or shared mappings are unavailable.
* Module filenames must be shorter than 4096 bytes and contain no NUL
  or remaining `..` substring after path normalization. Script jobs
  staging sibling fixtures still need a broader tree for cross-directory
  imports.
* CLDR, UCD and timezone queries can require files absent from a partial
  data checkout. Unavailable resources exit 96. The optional setup above
  supplies selected locale data only.
* The upstream heap registration and ready queues support registration
  and unregistration. The test allocator never reclaims weak objects
  or schedules finalizers. As required by Test262 `INTERPRETING.md`
  for hosts without collection, `$262.gc()` throws a catchable TypeError.
  Programs that require collection can fail or exhaust memory.
* The image executes compiled QC functions with the upstream language
  runtime. It has no experimental machine-code loader, worker pool or
  optimizing backend for JavaScript. Startup and memory differ from
  the normal executable.

## Storage and value representation

Use trusted input from the pinned expander. This is a migration check.
The syntax CLI reserves 4 MiB plus 4 KiB per input byte, capped
at 256 MiB. The initial intern index has 1,024 to 131,072 slots,
sized by the input length. At 75% occupancy it doubles up to 4,194,304
slots (32 MiB) and releases the previous index. Symbols stay in place.
At the final load threshold the host exits 95. Arena exhaustion exits 94. Minimal's `map-room` reserves virtual address
space and only written pages become resident. The process releases the
arena on exit. The upstream `big-decimal` fold creates a new decimal digit
list per input digit. Its total temporary space is quadratic for long
non-decimal BigInts in this noncollecting arena. A generated 600-digit
hexadecimal literal checks the CLI budget. Larger inputs can exhaust it.
Values use raw integers outside the reserved handle and
sentinel range. Minimal QC supplies string, decimal and closure layout
helpers, float32 conversion, power and remainder. Raw block, text and
state addresses are valid within a single process. The segment adapter
restores dynamic bindings on normal return or an abortive shift. Weak
objects remain live for the process lifetime. No finalizers run. The prototype
does not implement general continuations, a complete JavaScript runtime
or production garbage collection. The native checks exercise selected
paths in the translated code. The regular compiler is unchanged.
