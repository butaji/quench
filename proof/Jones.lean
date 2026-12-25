import Lean
/-!
Typed Jones optimality, stated once for every front end.

A front end is an interpreter in QC, so what `mix` leaves of a program is a QC term whatever the source
language was. `E` is the part of QC a typed program needs. It has no kind test, no allocation and no call
of the runtime: a residual that keeps one of them is not an `E`, and there is no theorem about it.

`Jones R T` compares a residual `R` with the typed program `T` it was made from: on every input on which
`T` answers, `R` gives the same answer, and its cost is at most the cost of `T` plus the stated slack.
Cost is the count of `qc/qx/work.qc` taken along the run: one for each operation, `if` and call.
-/
namespace Jones

/-- Positive normal binary64 values, represented as mant × 2^power.
    Only the fixed-point certificate uses this concrete subset. -/
structure Normal where
  mant : Nat
  power : Int
  deriving Repr, DecidableEq, BEq
namespace Normal
def valid (x : Normal) : Bool := decide (2^52 ≤ x.mant ∧ x.mant < 2^53 ∧ -1074 ≤ x.power ∧ x.power ≤ 971)

/-- Round (a/b) × 2^power to nearest, breaking ties toward even.
    Refuse values outside the normal exponent range. -/
def round (a b : Nat) (power : Int) : Option Normal := Id.run do
  if b == 0 || a == 0 then return none
  let e0 : Int := (a.log2 : Int) - b.log2
  let e := if e0 ≥ 0 then
    if a < b * 2^e0.toNat then e0 - 1 else e0
    else if a * 2^(-e0).toNat < b then e0 - 1 else e0
  if power + e < -1022 then return none
  let sh := 52 - e
  let n := if sh ≥ 0 then a * 2^sh.toNat else a
  let d := if sh < 0 then b * 2^(-sh).toNat else b
  let q := n / d
  let r := n % d
  let q := if 2*r > d || (2*r == d && q % 2 == 1) then q+1 else q
  let (q,p) := if q == 2^53 then (2^52, power + e - 51) else (q, power + e - 52)
  if -1074 ≤ p && p ≤ 971 then return some ⟨q,p⟩ else return none

def add (x y : Normal) : Option Normal :=
  let p := min x.power y.power
  let a := x.mant * 2^(x.power-p).toNat + y.mant * 2^(y.power-p).toNat
  round a 1 p

def mul (x y : Normal) : Option Normal := round (x.mant*y.mant) 1 (x.power+y.power)
def div (x y : Normal) : Option Normal := round x.mant y.mant (x.power-y.power)
def literal (a b : Nat) : Normal := (round a b 0).getD ⟨0,0⟩

-- Midpoints on either side of an odd significand, then a carry.
#guard round (2^53+1) 1 0 == some ⟨2^52, 1⟩
#guard round (2^53+3) 1 0 == some ⟨2^52+2, 1⟩
#guard round (2^54-1) 1 0 == some ⟨2^52, 2⟩
#guard round 1 1 (-1022) == some ⟨2^52, -1074⟩
#guard (round 1 1 (-1023)).isNone
#guard (round 1 1 1024).isNone
#guard (round 1 0 0).isNone

/-- Truncation on the positive normal subset, only for signed word results. -/
def trunc (x : Normal) : Option Int := do
  guard x.valid
  let n := x.mant * 2^x.power.toNat / 2^(-x.power).toNat
  guard (n < 2^63)
  return n

#guard (literal 7 2).trunc == some 3
#guard (literal (2^63) 1).trunc == none

end Normal

inductive Val
  | whole (n : Nat)     -- exact nonnegative integral binary64, including +0
  | normal (x : Normal)
  | int (n : Int)       -- a 64-bit integer
  | bool (b : Bool)
  | ref (l : Nat)       -- a block
  | other (n : Nat)     -- anything else (a float, a text), never looked into
  deriving DecidableEq, Repr

inductive Op
  | add | sub | and | eq | le | lt
  | mul | div | rem | or | xor | shl | shr
  | fadd | fsub | fmul | fdiv | frem | fpow | fsqrt | ffloor | flt | fle | feq | i2f | f2i
  deriving DecidableEq, Repr

/-- `var i` counts the lets around it first, innermost first, then the parameters in order. -/
inductive E
  | var (i : Nat)
  | lit (v : Val)
  | real (text : String)
  | op (o : Op) (as : List E)
  | ite (c a b : E)
  | lete (v b : E)
  | call (f : Nat) (as : List E)
  | load (p : E) (i : Int)
  | store (p : E) (i : Int) (v : E)
  | poll                 -- (%pause)

abbrev Prog := List E
abbrev Heap := Nat → Int → Val
abbrev Res := Option (Val × Heap × Nat)
abbrev Calls := Nat → List Val → Heap → Res

/-- What the proofs do not look into: every theorem holds for every choice of these. -/
structure Model where
  prim : Op → List Val → Option Val
  real : String → Val

def wrap (n : Int) : Int := Int.bmod n (2 ^ 64)
def band (a b : Int) : Int := (BitVec.ofInt 64 a &&& BitVec.ofInt 64 b).toInt
def bit (p : Prop) [Decidable p] : Val := .int (if p then 1 else 0)
def truthy : Val → Bool
  | .int n => n != 0
  | .bool b => b
  | _ => true

/-- A closed computation can use exact binary64 arithmetic while every
    reached result stays in the safe integer range. No rounding, negative
    zero or fallback to an unspecified model is admitted here. -/
def whole (n : Nat) : Option Val := if n < 2^53 then some (.whole n) else none

#guard whole (2^53 - 1) == some (.whole (2^53 - 1))
#guard whole (2^53) == none

/-- Integer operations stop on anything but integers, as the kernel does. -/
def apply (M : Model) : Op → List Val → Option Val
  | .add, [.int a, .int b] => some (.int (wrap (a + b)))
  | .sub, [.int a, .int b] => some (.int (wrap (a - b)))
  | .mul, [.int a, .int b] => some (.int (wrap (a * b)))
  | .and, [.int a, .int b] => some (.int (band a b))
  | .eq, [.int a, .int b] => some (bit (a = b))
  | .le, [.int a, .int b] => some (bit (a ≤ b))
  | .lt, [.int a, .int b] => some (bit (a < b))
  | .add, _ | .sub, _ | .mul, _ | .and, _ | .eq, _ | .le, _ | .lt, _ => none
  | .fadd, [.whole a, .whole b] => whole (a+b)
  | .fmul, [.whole a, .whole b] => whole (a*b)
  | .fsub, [.whole a, .whole b] => if b ≤ a then whole (a-b) else none
  | .flt, [.whole a, .whole b] => some (bit (a < b))
  | .i2f, [.int a] => if 0 ≤ a then whole a.toNat else none
  | .fadd, [.normal a, .normal b] => (Normal.add a b).map Val.normal
  | .fmul, [.normal a, .normal b] => (Normal.mul a b).map Val.normal
  | .fdiv, [.normal a, .normal b] => (Normal.div a b).map Val.normal
  | .f2i, [.normal x] => x.trunc.map Val.int
  | o, as => M.prim o as

def Heap.put (h : Heap) (l : Nat) (i : Int) (v : Val) : Heap :=
  fun l' i' => if l' = l ∧ i' = i then v else h l' i'

mutual
/-- A term under what its calls answer: the value, the heap after, the cost. -/
def ev (M : Model) (C : Calls) : E → List Val → Heap → Res
  | .var i, env, h => env[i]?.bind fun v => some (v, h, 0)
  | .lit v, _, h => some (v, h, 0)
  | .real t, _, h => some (M.real t, h, 0)
  | .op o as, env, h =>
    (evs M C as env h).bind fun (vs, h, c) => (apply M o vs).bind fun v => some (v, h, c + 1)
  | .ite t a b, env, h =>
    (ev M C t env h).bind fun (v, h, c) =>
      (if truthy v then ev M C a env h else ev M C b env h).bind fun (r, h, c') => some (r, h, c + c' + 1)
  | .lete v b, env, h =>
    (ev M C v env h).bind fun (x, h, c) => (ev M C b (x :: env) h).bind fun (r, h, c') => some (r, h, c + c')
  | .call f as, env, h =>
    (evs M C as env h).bind fun (vs, h, c) => (C f vs h).bind fun (r, h, c') => some (r, h, c + c' + 1)
  | .load p i, env, h =>
    (ev M C p env h).bind fun (x, h, c) => match x with | .ref l => some (h l i, h, c + 1) | _ => none
  | .store p i v, env, h =>
    (ev M C p env h).bind fun (x, h, c) => (ev M C v env h).bind fun (y, h, c') =>
      match x with | .ref l => some (y, h.put l i y, c + c' + 1) | _ => none
  | .poll, _, h => some (.int 0, h, 1)
def evs (M : Model) (C : Calls) : List E → List Val → Heap → Option (List Val × Heap × Nat)
  | [], _, h => some ([], h, 0)
  | a :: as, env, h =>
    (ev M C a env h).bind fun (v, h, c) => (evs M C as env h).bind fun (vs, h, c') => some (v :: vs, h, c + c')
end

/-- The calls of a program, to depth `n`. -/
def run (M : Model) (P : Prog) : Nat → Calls
  | 0 => fun _ _ _ => none
  | n + 1 => fun f as h => P[f]?.bind fun b => ev M (run M P n) b as h

/-- How a function `f` of the residual stands for a function `g` of the program: on which arguments, and
    where the caller finds the answer. -/
structure Row where
  f : Nat
  g : Nat
  args : Model → List Val → List Val → Prop                      -- arguments of `f`, arguments of `g`
  ans : List Val → Val → Heap → Val → Heap → Prop := fun _ v h w h' => w = v ∧ h' = h
  once : Nat := 0                                                -- what one call from outside may cost more

/-- What the residual may cost beyond the program: `once`, and `per` for each `every` of the program's cost
    (the collector's safepoints). All zero is Jones optimality in the strict sense. -/
structure Slack where
  once : Nat := 0
  per : Nat := 0
  every : Nat := 1
def Slack.over (s : Slack) (c : Nat) : Nat := s.once + s.per * (c / s.every)

/-- Typed Jones optimality of the residual `R` against the typed program `T` it was made from. -/
def Jones (R T : Prog) (row : Row) (s : Slack) : Prop :=
  ∀ (M : Model) (as bs : List Val) (h : Heap) (n : Nat) (v : Val) (h₁ : Heap) (c : Nat),
    row.args M as bs → run M T n row.g bs h = some (v, h₁, c) →
    ∃ m w h₂ c', run M R m row.f as h = some (w, h₂, c') ∧ row.ans as v h₁ w h₂ ∧ c' ≤ c + s.over c

/-! ## More depth never changes an answer -/

def Below (C D : Calls) : Prop := ∀ f as h r, C f as h = some r → D f as h = some r

mutual
theorem ev_mono {M C D} (cd : Below C D) : ∀ e env h r, ev M C e env h = some r → ev M D e env h = some r
  | .var _, _, _, _, hr => by simpa [ev] using hr
  | .lit _, _, _, _, hr => by simpa [ev] using hr
  | .real _, _, _, _, hr => by simpa [ev] using hr
  | .poll, _, _, _, hr => by simpa [ev] using hr
  | .op o as, env, h, r, hr => by
    simp only [ev, Option.bind_eq_some_iff] at hr ⊢
    obtain ⟨x, hx, hr⟩ := hr; exact ⟨x, evs_mono cd _ _ _ _ hx, hr⟩
  | .ite t a b, env, h, r, hr => by
    simp only [ev, Option.bind_eq_some_iff] at hr ⊢
    obtain ⟨x, hx, y, hy, hr⟩ := hr
    refine ⟨x, ev_mono cd _ _ _ _ hx, y, ?_, hr⟩
    split at hy
    · rename_i ht; rw [ite_eq_left ht]; exact ev_mono cd _ _ _ _ hy
    · rename_i ht; rw [ite_eq_right ht]; exact ev_mono cd _ _ _ _ hy
  | .lete v b, env, h, r, hr => by
    simp only [ev, Option.bind_eq_some_iff] at hr ⊢
    obtain ⟨x, hx, y, hy, hr⟩ := hr
    exact ⟨x, ev_mono cd _ _ _ _ hx, y, ev_mono cd _ _ _ _ hy, hr⟩
  | .call f as, env, h, r, hr => by
    simp only [ev, Option.bind_eq_some_iff] at hr ⊢
    obtain ⟨x, hx, y, hy, hr⟩ := hr
    exact ⟨x, evs_mono cd _ _ _ _ hx, y, cd _ _ _ _ hy, hr⟩
  | .load p i, env, h, r, hr => by
    simp only [ev, Option.bind_eq_some_iff] at hr ⊢
    obtain ⟨x, hx, hr⟩ := hr; exact ⟨x, ev_mono cd _ _ _ _ hx, hr⟩
  | .store p i v, env, h, r, hr => by
    simp only [ev, Option.bind_eq_some_iff] at hr ⊢
    obtain ⟨x, hx, y, hy, hr⟩ := hr
    exact ⟨x, ev_mono cd _ _ _ _ hx, y, ev_mono cd _ _ _ _ hy, hr⟩
theorem evs_mono {M C D} (cd : Below C D) : ∀ es env h r, evs M C es env h = some r → evs M D es env h = some r
  | [], _, _, _, hr => by simpa [evs] using hr
  | a :: as, env, h, r, hr => by
    simp only [evs, Option.bind_eq_some_iff] at hr ⊢
    obtain ⟨x, hx, y, hy, hr⟩ := hr
    exact ⟨x, ev_mono cd _ _ _ _ hx, y, evs_mono cd _ _ _ _ hy, hr⟩
end

theorem run_step {M P} : ∀ n, Below (run M P n) (run M P (n + 1))
  | 0 => fun _ _ _ _ h => by simp [run] at h
  | n + 1 => fun f as h r hr => by
    simp only [run, Option.bind_eq_some_iff] at hr ⊢
    obtain ⟨b, hb, hr⟩ := hr; exact ⟨b, hb, ev_mono (run_step n) _ _ _ _ hr⟩

theorem run_le {M P n m} (h : n ≤ m) : Below (run M P n) (run M P m) := by
  induction h with
  | refl => exact fun _ _ _ _ h => h
  | step _ ih => exact fun f as h r hr => run_step _ _ _ _ _ (ih f as h r hr)

/-! ## Rule 1: two programs in step -/

def Meets (M : Model) (rows : List Row) (CR CT : Calls) : Prop :=
  ∀ row ∈ rows, ∀ as bs h v h₁ c, row.args M as bs → CT row.g bs h = some (v, h₁, c) →
    ∃ w h₂ c', CR row.f as h = some (w, h₂, c') ∧ row.ans as v h₁ w h₂ ∧ c' ≤ c + row.once

/-- A call that answers answers the same when its body is put in its place. -/
def Opens (M : Model) (T : Prog) (CT : Calls) : Prop :=
  ∀ g bs h r, CT g bs h = some r → (T[g]?.bind fun b => ev M CT b bs h) = some r

/-- Only calls proven to preserve the heap may be permuted. -/
def Preserves (C : Calls) : Prop :=
  ∀ f xs h v h' c, C f xs h = some (v,h',c) → h' = h

mutual
def readOnly : E → Bool
  | .var _ | .lit _ | .real _ => true
  | .ite t a b => readOnly t && readOnly a && readOnly b
  | .lete a b => readOnly a && readOnly b
  | .op _ xs | .call _ xs => readOnlyArgs xs
  | _ => false
def readOnlyArgs : List E → Bool
  | [] => true
  | a :: xs => readOnly a && readOnlyArgs xs
end

mutual
theorem ev_heap {M C} (p : Preserves C) : ∀ e env h v h' c,
    readOnly e = true → ev M C e env h = some (v,h',c) → h' = h
  | .var _, _, _, _, _, _, _, hr => by simp [ev] at hr; grind
  | .lit _, _, _, _, _, _, _, hr
  | .real _, _, _, _, _, _, _, hr => by simp [ev] at hr; grind
  | .load .., _, _, _, _, _, ok, _
  | .store .., _, _, _, _, _, ok, _
  | .poll, _, _, _, _, _, ok, _ => by simp [readOnly] at ok
  | .op o xs, env, h, v, h', c, ok, hr => by
    simp [ev, Option.bind_eq_some_iff] at hr
    obtain ⟨_,_,_,hx,_,_,_,rfl,_⟩ := hr
    exact evs_heap p xs env h _ _ _ ok hx
  | .call f xs, env, h, v, h', c, ok, hr => by
    simp [ev, Option.bind_eq_some_iff] at hr
    obtain ⟨_,_,_,hx,_,_,_,hy,_,rfl,_⟩ := hr
    exact (p _ _ _ _ _ _ hy).trans (evs_heap p xs env h _ _ _ ok hx)
  | .lete a b, env, h, v, h', c, ok, hr => by
    simp [readOnly] at ok
    simp [ev, Option.bind_eq_some_iff] at hr
    obtain ⟨_,_,_,hx,_,_,_,hy,_,rfl,_⟩ := hr
    exact (ev_heap p b _ _ _ _ _ ok.2 hy).trans (ev_heap p a env h _ _ _ ok.1 hx)
  | .ite t a b, env, h, v, h', c, ok, hr => by
    simp [readOnly] at ok
    simp [ev, Option.bind_eq_some_iff] at hr
    obtain ⟨_,_,_,hx,_,_,_,hy,_,rfl,_⟩ := hr
    refine Eq.trans ?_ (ev_heap p t env h _ _ _ ok.1.1 hx)
    split at hy
    · exact ev_heap p a _ _ _ _ _ ok.1.2 hy
    · exact ev_heap p b _ _ _ _ _ ok.2 hy
theorem evs_heap {M C} (p : Preserves C) : ∀ es env h vs h' c,
    readOnlyArgs es = true → evs M C es env h = some (vs,h',c) → h' = h
  | [], _, _, _, _, _, _, hr => by simp [evs] at hr; grind
  | a :: xs, env, h, vs, h', c, ok, hr => by
    simp [readOnlyArgs] at ok
    simp [evs, Option.bind_eq_some_iff] at hr
    obtain ⟨_,_,_,hx,_,_,_,hy,_,rfl,_⟩ := hr
    exact (evs_heap p xs _ _ _ _ _ ok.2 hy).trans (ev_heap p a env h _ _ _ ok.1 hx)
end

theorem run_heap {M T} (ok : T.all readOnly = true) : ∀ n, Preserves (run M T n)
  | 0 => by intro f xs h v h' c hr; simp [run] at hr
  | n+1 => by
    intro f xs h v h' c hr
    simp only [run, Option.bind_eq_some_iff] at hr
    obtain ⟨e, he, hv⟩ := hr
    exact ev_heap (run_heap ok n) e xs h v h' c (List.all_eq_true.mp ok e (List.mem_of_getElem? he)) hv

/-- When each body meets its row under calls that meet theirs, the programs meet at every depth. The program's
    calls may be opened on the way: that is how a helper the residual has no call of, and the last pass of a
    loop that tests at its other end, are answered. -/
theorem in_step {R T} (rows : List Row)
    (step : ∀ M CR CT, (Opens M T CT ∧ (T.all readOnly = true → Preserves CT)) → Meets M rows CR CT →
      Meets M rows (fun f as h => R[f]?.bind fun b => ev M CR b as h) (fun f as h => T[f]?.bind fun b => ev M CT b as h)) :
    ∀ row ∈ rows, Jones R T row { once := row.once } := by
  have all (M) : ∀ n, Meets M rows (run M R n) (run M T n) := by
    intro n
    induction n with
    | zero => exact fun _ _ _ _ _ _ _ _ _ h => by simp [run] at h
    | succ n ih => exact step M _ _ ⟨fun g bs h r hr => run_step n g bs h r hr, fun ok => run_heap ok n⟩ ih
  intro row hr M as bs h n v h₁ c ha ht
  obtain ⟨w, h₂, c', hw, hans, hc⟩ := all M n row hr as bs h v h₁ c ha ht
  exact ⟨n, w, h₂, c', hw, hans, by simp [Slack.over]; omega⟩

/-! ## Rule 2: a counted loop with a safepoint after each strip of 4096 passes -/

theorem wrap_id {n : Int} (h : -2 ^ 62 ≤ n) (h' : n ≤ 2 ^ 62) : wrap n = n := by
  unfold wrap; rw [Int.bmod_def]; omega

/-- A rotated countdown executes its body before testing the next counter. -/
structure Down (lo i hi : Int) : Prop where
  lower : lo ≤ i
  upper : i ≤ hi

theorem down_step {lo i hi : Int} (h : Down lo i hi) (a : 0 ≤ lo) (b : hi ≤ 2 ^ 61) :
    wrap (i + -1) = i + -1 ∧ decide (i < lo) = false ∧
    ((i = lo ∧ decide (i + -1 < lo) = true) ∨ (lo ≤ i + -1 ∧ decide (i + -1 < lo) = false)) := by
  obtain ⟨_, _⟩ := h
  simp only [decide_eq_true_eq, decide_eq_false_iff_not]
  exact ⟨wrap_id (by omega) (by omega), by omega, by omega⟩

theorem next_id {lo i hi : Int} (l : lo ≤ i) (h : i ≤ hi) (a : 0 ≤ lo) (b : hi ≤ 2 ^ 61) : wrap (i + 1) = i + 1 :=
  wrap_id (by omega) (by omega)

theorem past_last (i : Int) : ¬ i + 1 ≤ i := by omega
theorem last_or_not {i hi : Int} (_ : i ≤ hi) : (i ≠ hi ∧ i + 1 ≤ hi) ∨ i = hi := by omega

/-- What rule 2 asks. The program's loop is `w`, on `at_ i s` in pass `i` with `s` carried in; the residual's is
    `f`, on `arg i e s` where `e` is the last pass before the next safepoint. A pass of the residual costs what
    the program's costs; the pass that ends a strip costs up to 4 more, and the last pass nothing more. -/
structure Counted {σ : Type} (M : Model) (R T : Prog) (f w : Nat) (lo n : Int)
    (at_ : Int → σ → List Val) (arg : Int → Int → σ → List Val) (ans : σ → Val) : Prop where
  low : 0 ≤ lo
  high : n ≤ 2 ^ 61
  pass : ∀ CT i s h r, lo ≤ i → i ≤ n → (T[w]?.bind fun t => ev M CT t (at_ i s) h) = some r →
    ∃ s' v h' c c', CT w (at_ (i + 1) s') h = some (v, h', c) ∧ r = (v, h', c') ∧ c + 4 ≤ c' ∧
      ∀ CR e, i ≤ e → e ≤ n →
        (i ≠ e → ∀ x hx cx, CR f (arg (i + 1) e s') h = some (x, hx, cx) →
          (R[f]?.bind fun t => ev M CR t (arg i e s) h) = some (x, hx, cx + (c' - c))) ∧
        (i = e → e ≠ n → ∀ x hx cx, CR f (arg (i + 1) (e + 4096) s') h = some (x, hx, cx) →
          ∃ k, k ≤ 4 ∧ (R[f]?.bind fun t => ev M CR t (arg i e s) h) = some (x, hx, cx + (c' - c) + k)) ∧
        (i = e → e = n → (R[f]?.bind fun t => ev M CR t (arg i e s) h) = some (ans s', h, c' - c))
  stop : ∀ CT s h r, (T[w]?.bind fun t => ev M CT t (at_ (n + 1) s) h) = some r → ∃ c, r = (ans s, h, c)

/-- The arguments of a loop entered at any pass from `lo` to `n`, with the end of its strip: what comes after that is whole strips. -/
def loopArgs {σ : Type} (lo n : Int) (at_ : Int → σ → List Val) (arg : Int → Int → σ → List Val) (as bs : List Val) : Prop :=
  ∃ i e s, lo ≤ i ∧ i ≤ e ∧ e ≤ n ∧ (n - e) % 4096 = 0 ∧ as = arg i e s ∧ bs = at_ i s

theorem counted {σ : Type} {R T : Prog} {f w : Nat} {lo n : Int}
    {at_ : Int → σ → List Val} {arg : Int → Int → σ → List Val} {ans : σ → Val}
    (k : ∀ M, Counted M R T f w lo n at_ arg ans) :
    Jones R T { f, g := w, args := fun _ => loopArgs lo n at_ arg } { per := 4, every := 16384 } := by
  have all (M : Model) : ∀ (m : Nat) (i e : Int) (s : σ) (h : Heap) v h' c, lo ≤ i → i ≤ e → e ≤ n → (n - e) % 4096 = 0 →
      run M T m w (at_ i s) h = some (v, h', c) →
      h' = h ∧ 4 * (n - i + 1) ≤ c ∧ ∃ N c', run M R N f (arg i e s) h = some (v, h, c') ∧ (c' : Int) ≤ c + 4 * ((n - e) / 4096) := by
    intro m
    induction m with
    | zero => intro i e s h v h' c _ _ _ _ hr; simp [run] at hr
    | succ m ih =>
      intro i e s h v h' c hi he hn hw hr
      obtain ⟨s', v', h₂, c₂, c₃, hc, hv, hle, hR⟩ := (k M).pass _ i s h _ hi (by omega) hr
      cases hv
      by_cases q : i = e
      · by_cases z : e = n
        · -- the last pass: the program goes round once more, only to stop
          cases m with
          | zero => simp [run] at hc
          | succ m =>
            have hin : i = n := by omega
            rw [hin] at hc
            obtain ⟨cx, hx⟩ := (k M).stop _ _ _ _ hc
            cases hx
            exact ⟨rfl, by omega, 1, _, (hR (run M R 0) e he hn).2.2 q z, by omega⟩
        · obtain ⟨hh, hlow, N, c', hN, hc'⟩ := ih (i + 1) (e + 4096) s' h _ _ _
            (by omega) (by omega) (by omega) (by omega) hc
          subst hh
          obtain ⟨j, hj, hrun⟩ := (hR (run M R N) e he hn).2.1 q z _ _ _ hN
          refine ⟨rfl, by omega, N + 1, c' + (c - c₂) + j, hrun, by omega⟩
      · obtain ⟨hh, hlow, N, c', hN, hc'⟩ := ih (i + 1) e s' h _ _ _ (by omega) (by omega) hn hw hc
        subst hh
        exact ⟨rfl, by omega, N + 1, c' + (c - c₂), (hR (run M R N) e he hn).1 q _ _ _ hN, by omega⟩
  rintro M as bs h m v h₁ c ⟨i, e, s, hi, he, hn, hw, rfl, rfl⟩ hr
  obtain ⟨hh, hlow, N, c', hR, hc⟩ := all M m i e s h v h₁ c hi he hn hw hr
  exact ⟨N, v, h, c', hR, ⟨rfl, hh.symm⟩, by simp [Slack.over]; omega⟩

/-! ## The tactics: one for each rule, the same for every front end -/

theorem sub_one {M : Model} {v : Val} : apply M .sub [v, .int 1] = apply M .add [v, .int (-1)] := by
  cases v <;> simp [apply]
  congr 1
/-- Multiplication by one may wrap a noncanonical input, but a following
    wrapping addition absorbs that wrap for every integer representative. -/
theorem add_after_one {M x v} (prod : apply M .mul [x, .int 1] = some v) (s : Val) :
    apply M .add [s, v] = apply M .add [s, x] := by
  cases x <;> simp [apply] at prod
  subst v
  cases s <;> simp [apply, wrap, Int.add_bmod_bmod]

theorem add_int {M a b} : apply M .add [.int a, .int b] = some (.int (wrap (a + b))) := rfl
theorem le_int {M a b} : apply M .le [.int a, .int b] = some (bit (a ≤ b)) := rfl
theorem strict_of_ne {i j : Int} (le : i ≤ j) (ne : i ≠ j) : i < j := by omega
theorem lt_int {M a b} : apply M .lt [.int a, .int b] = some (bit (a < b)) := rfl
theorem eq_int {M a b} : apply M .eq [.int a, .int b] = some (bit (a = b)) := rfl
theorem truthy_bit {p : Prop} [Decidable p] : truthy (bit p) = decide p := by by_cases h : p <;> simp [bit, truthy, h]

section
open Lean Elab Tactic Meta

/-- What a run waits for: an operation, a test or a call with nothing left to run inside it. -/
def waiting (ty : Expr) (want : Expr → Bool) : Option Expr :=
  let waits (e : Expr) := e.isAppOfArity ``apply 3 || e.isAppOfArity ``truthy 1 || (e.getAppFn.isFVar && e.getAppNumArgs == 3)
  ty.find? fun e => !e.hasLooseBVars && waits e && want e && e.getAppArgs.all fun a => (a.find? waits).isNone

syntax "open_body " ident ident : tactic
macro_rules | `(tactic| open_body $h $T:ident) => `(tactic| simp only [$T:ident, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some] at $h:ident)

/-- What the context says of integers, as terms for `simp`. -/
def bounds : TacticM (Array Term) := withMainContext do
  (← getLCtx).foldlM (init := #[]) fun found d => do
    if d.isImplementationDetail then return found
    let ty ← instantiateMVars d.type
    if ty.isAppOfArity ``Eq 3 && ty.getArg! 0 == mkConst ``Bool then return found.push (← Term.exprToSyntax d.toExpr) else
    if (ty.isAppOfArity ``LT.lt 4 || ty.isAppOfArity ``LE.le 4 || ty.isAppOfArity ``Eq 3 || ty.isAppOfArity ``Ne 3) && ty.getArg! 0 == mkConst ``Int then return found.push (← Term.exprToSyntax d.toExpr) else return found

/-- Runs the program's side to its end, one goal for each way it can go. A call of a function in the list, one
    the residual has no call of, is opened where it stands. -/
syntax "run_opaque " ident : tactic
elab_rules : tactic | `(tactic| run_opaque $h) => do
  evalTactic (← `(tactic| try simp only [ev, evs, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some, Option.bind_none,
    ite_true, ite_false, reduceIte, Bool.false_eq_true, reduceCtorEq, Nat.zero_add, Nat.add_zero] at $h:ident))
  unless (← getUnsolvedGoals).isEmpty do withMainContext do
    if let some e := waiting (← instantiateMVars (← getLocalDeclFromUserName h.getId).type) fun _ => true then
      let t ← Term.exprToSyntax e
      if e.getAppFn.isFVar then evalTactic (← `(tactic| (rcases hq : $t with _ | ⟨_, _, _⟩ <;> simp only [hq] at $h:ident <;> run_opaque $h)))
      else evalTactic (← `(tactic| (cases hq : $t <;> simp only [hq] at $h:ident <;> run_opaque $h)))
syntax "run_program " ident ident ident "[" num,* "]" : tactic
elab_rules : tactic | `(tactic| run_program $h $opens $T [$helpers,*]) => do
  let known := #[← `(Int.le_refl)] ++ (← bounds)
  evalTactic (← `(tactic| try simp only [ev, evs, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some, Option.bind_none,
    ite_true, ite_false, reduceIte, Bool.false_eq_true, reduceCtorEq, Nat.zero_add, Nat.add_zero, sub_one, add_int, le_int, lt_int, eq_int, truthy_bit,
    past_last, Int.reduceLE, Int.reduceLT, decide_true, decide_false, decide_eq_true_eq, $[$known:term],*] at $h:ident))
  unless (← getUnsolvedGoals).isEmpty do withMainContext do
    let ty ← instantiateMVars (← getLocalDeclFromUserName h.getId).type
    if let some e := waiting ty fun _ => true then
      let t ← Term.exprToSyntax e
      let helper := e.getAppFn.isFVar && helpers.getElems.any fun k => (e.getArg! 0).nat? == some k.getNat
      if helper then
        evalTactic (← `(tactic| (rcases hq : $t with _ | ⟨_, _, _⟩ <;> simp only [hq, Option.bind_some, Option.bind_none, reduceCtorEq] at $h:ident)))
        unless (← getUnsolvedGoals).isEmpty do
          evalTactic (← `(tactic| (have hu := ($opens).1 _ _ _ _ hq; clear hq; open_body hu $T; run_program hu $opens $T [$helpers,*])))
          evalTactic (← `(tactic| all_goals (cases hu; run_program $h $opens $T [$helpers,*])))
      else if e.getAppFn.isFVar then
        evalTactic (← `(tactic| (rcases hq : $t with _ | ⟨_, _, _⟩ <;> simp only [hq] at $h:ident <;>
          (try (have hp := ($opens).2 (by decide) _ _ _ _ _ _ hq; subst hp)) <;>
          run_program $h $opens $T [$helpers,*])))
      else evalTactic (← `(tactic| (cases hq : $t <;> simp only [hq] at $h:ident <;>
        (try simp only [Option.bind_some, add_after_one hq] at $h:ident) <;> run_program $h $opens $T [$helpers,*])))

/-- The arguments of a call fit a row. -/
macro "row_args" : tactic => do
  let hole ← `(term| _)
  let plain ← (Array.range 9).mapM fun n => do `(tactic| exact ⟨$(Array.replicate n hole),*, rfl, rfl⟩)
  let bounded ← (Array.range 9).mapM fun n => do `(tactic| exact ⟨$(Array.replicate (n + 1) hole),*, ⟨by omega, by omega⟩, rfl, rfl⟩)
  let all := plain ++ bounded
  `(tactic| first $[| $all:tactic]*)

/-- Runs the residual's side with what the program's run found out, answering its calls by the rows. -/
syntax "run_residual" : tactic
elab_rules : tactic | `(tactic| run_residual) => do
  let found ← withMainContext do
    (← getLCtx).foldlM (init := #[]) fun (found : Array Term) d => do
      if d.isImplementationDetail || !(← instantiateMVars d.type).isEq then return found else return found.push (← Term.exprToSyntax d.toExpr)
  let found := (← bounds) ++ found
  evalTactic (← `(tactic| try simp only [ev, evs, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some,
    Option.bind_none, ite_true, ite_false, reduceIte, Bool.false_eq_true, reduceCtorEq, Nat.zero_add, Nat.add_zero, sub_one, add_int, le_int, lt_int, eq_int,
    truthy_bit, past_last, Int.lt_irrefl, decide_true, decide_false, decide_eq_true_eq, $[$found:term],*]))
  unless (← getUnsolvedGoals).isEmpty do withMainContext do
    if let some e := waiting (← instantiateMVars (← getMainTarget)) (·.getAppFn.isFVar) then
      let as ← Term.exprToSyntax (e.getArg! 1)
      for d in ← getLCtx do
        if d.isImplementationDetail || !d.type.isForall || (d.type.find? (· == e.appFn!.appFn!)).isNone then continue
        -- only a row of a function the program has called here
        let callOf (ty : Expr) := ty.find? fun c => c.getAppFn.isFVar && c.getAppNumArgs == 3 && c.getAppFn != e.getAppFn
        let some theirs := callOf d.type | continue
        unless (← getLCtx).any fun d' => !d'.type.isForall && (callOf d'.type).any (·.appFn!.appFn! == theirs.appFn!.appFn!) do continue
        let row ← Term.exprToSyntax d.toExpr
        let saved ← saveState
        try
          withoutRecover do
            evalTactic (← `(tactic| obtain ⟨_, _, _, hr, hans, _⟩ := $row $as _ _ _ _ _ (by row_args) (by assumption)))
            evalTactic (← `(tactic| first | (obtain ⟨ha, hb⟩ := hans; subst ha hb) | (obtain ⟨_, ha, hb⟩ := hans; cases ha; subst hb)))
            evalTactic (← `(tactic| run_residual))
          return
        catch _ => saved.restore
      throwError "no row answers {e}"

/-- Try matching the residual directly, then open at most `n` calls.
    A folded iteration may belong to an argument of the last call. -/
syntax "in_answer " num ident ident "[" num,* "]" : tactic
elab_rules : tactic | `(tactic| in_answer $n $opens $T [$helpers,*]) => do
  let saved ← saveState
  try
    withoutRecover do evalTactic (← `(tactic| (run_residual; refine ⟨_, _, _, rfl, ?_, by (try dsimp only); omega⟩; first | exact ⟨rfl, rfl⟩ | exact ⟨_, rfl, rfl⟩)))
  catch failed =>
    if n.getNat == 0 then throw failed
    saved.restore
    let calls ← withMainContext do (← getLCtx).foldlM (init := #[]) fun (found : Array Term) d => do
      if d.isImplementationDetail then return found
      let some (_, l, _) := (← instantiateMVars d.type).eq? | return found
      if l.getAppFn.isFVar && l.getAppNumArgs == 3 then return found.push (← Term.exprToSyntax d.toExpr) else return found
    let less := Syntax.mkNumLit (toString (n.getNat - 1))
    for call in calls do
      try
        withoutRecover do
          evalTactic (← `(tactic| (have hu := ($opens).1 _ _ _ _ $call; open_body hu $T; run_program hu $opens $T [$helpers,*])))
          evalTactic (← `(tactic| all_goals (cases hu; in_answer $less $opens $T [$helpers,*])))
        return
      catch _ => saved.restore
    throw failed

end

/-- Rule 1. Every body runs once, with calls that meet their rows; a row that counts from `lo` to `hi` runs
    once for its last pass and once for the others. The list names the program's functions with no row. -/
macro "by_steps" rows:ident R:ident T:ident "[" helpers:num,* "]" : tactic => `(tactic| (
  refine in_step $rows ?_ _ (by simp [$rows:ident])
  intro M CR CT opens ih
  simp only [Meets, $rows:ident, List.mem_cons, List.not_mem_nil, or_false, forall_eq_or_imp, forall_eq] at ih ⊢
  repeat (obtain ⟨_, ih⟩ : _ ∧ _ := ih)
  repeat' apply And.intro
  all_goals
    intro as bs h v h₁ c ha ht
    repeat (obtain ⟨_, ha⟩ : ∃ _, _ := ha)
    first
      | (obtain ⟨range, ha, hb⟩ : Down _ _ _ ∧ _ ∧ _ := ha
         subst ha hb
         obtain ⟨down, before, step⟩ := down_step range (by decide) (by decide)
         obtain ⟨lo, hi⟩ := range
         rcases step with ⟨last, doneTest⟩ | ⟨more, continueTest⟩)
      | (obtain ⟨⟨lo, hi⟩, ha, hb⟩ : ((_ : Int) ≤ _ ∧ (_ : Int) ≤ _) ∧ _ ∧ _ := ha
         subst ha hb
         have up := next_id lo hi (by decide) (by decide)
         rcases last_or_not hi with ⟨ne,step⟩ | last)
      | (obtain ⟨ha, hb⟩ := ha; subst ha hb)
  all_goals
    try subst last
    simp only [$R:ident, $T:ident, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some] at ht ⊢
    run_program ht opens $T [$helpers,*]
    all_goals (cases ht; in_answer 2 opens $T [$helpers,*])))

/-- Rule 2. `at_` is how the program's loop is called in pass `i`, `arg` how the residual's is, `ans` what both
    answer, `next` the shape of what a pass carries on, `lo` the first pass. -/
macro "by_counting" R:ident T:ident at_:ident arg:ident ans:ident lo:term:max next:term:max : tactic => `(tactic| (
  refine counted (ans := $ans) fun M => ⟨by decide, by decide, ?_, ?_⟩
  · intro CT i s h r hi hn ht
    simp only [$T:ident, $at_:ident, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some] at ht
    run_opaque ht
    all_goals first
      | (exfalso; have := @wrap_id; grind [apply, bit, truthy])
      | (cases ht
         have w1 : wrap (i + 1) = i + 1 := wrap_id (by omega) (by omega)
         have up : ∀ v, apply M .add [.int i, .int 1] = some v → v = .int (i + 1) := by
           intro v hv; simp only [apply, w1, Option.some.injEq] at hv; exact hv.symm
         have shifted : ∀ k v, apply M .add [.int (i + k), .int 1] = some v → 0 ≤ k + $lo → k ≤ 4096 → v = .int (i + 1 + k) := by
           intro k v hv _ _
           have w : wrap (i + k + 1) = i + 1 + k := by rw [wrap_id (by omega) (by omega)]; omega
           simp only [apply, w, Option.some.injEq] at hv; exact hv.symm
         first
           | (have := up _ (by assumption); subst this)
           | (have := shifted _ _ (by assumption) (by decide) (by decide); subst this)
         refine ⟨$next, ?_, ?_, ?_, ?_, ?called, ?same, ?cost, ?left⟩
         case called => simp only [$at_:ident]; assumption
         case same => rfl
         case cost => omega
         case left =>
           intro CR e he hen
           refine ⟨fun ne x hx cx hc => ?_, fun eq ne x hx cx hc => ?_, fun eq en => ?_⟩
           · simp only [$arg:ident, $R:ident, List.getElem?_cons_zero, Option.bind_some] at hc ⊢
             have strict := strict_of_ne he ne
             run_residual
             simp [apply, bit, truthy, ne, w1, hc]
             try omega
           · subst eq
             simp only [$arg:ident, $R:ident, List.getElem?_cons_zero, Option.bind_some] at hc ⊢
             have w2 : wrap (i + 4096) = i + 4096 := wrap_id (by omega) (by omega)
             have strict := strict_of_ne hen ne
             run_residual
             exact ⟨4, by omega, by simp [apply, bit, truthy, ne, w1, w2, hc]; try omega⟩
           · subst eq en
             simp only [$arg:ident, $ans:ident, $R:ident, List.getElem?_cons_zero, Option.bind_some]
             run_residual
             simp [apply, bit, truthy]
             try omega)
  · intro CT s h r ht
    simp only [$T:ident, $at_:ident, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some] at ht
    simp [ev, evs, apply, bit, truthy] at ht
    first | exact ⟨_, ht.symm⟩ | (simp only [$ans:ident]; exact ⟨_, ht.symm⟩)))

/-! ## Closed integer progressions
The paired-endpoint formula avoids doubling a possibly large sum. The same
per-turn budget as the specializer bounds every prefix and keeps integer
increments and additions inside the exact range of binary64. -/
namespace Progression
def total (first stride : Nat) : Nat → Nat
  | 0 => 0
  | n + 1 => total first stride n + (first + n * stride)

theorem twice (a d n : Nat) :
    2 * total a d n + n * d = n * (2 * a + n * d) := by
  induction n with
  | zero => simp [total]
  | succ n ih => rw [total]; grind

def series (first last count : Nat) :=
  let half := count / 2
  half * first + half * last +
    (if count % 2 = 0 then 0 else first + (last - first) / 2)

theorem exact (a d n : Nat) :
    series a (a + (n - 1) * d) n = total a d n := by
  have h := twice a d n
  have parity : (∃ k, n = 2*k) ∨ (∃ k, n = 2*k + 1) := by
    by_cases e : n % 2 = 0
    · exact .inl ⟨n/2, by omega⟩
    · exact .inr ⟨n/2, by omega⟩
  rcases parity with ⟨k, hk⟩ | ⟨k, hk⟩
  · cases k with
    | zero => subst n; simp [series, total]
    | succ k =>
      have hl : n - 1 = 2*k+1 := by omega
      have hh : n / 2 = k+1 := by omega
      have he : n % 2 = 0 := by omega
      simp only [series, hl, hh, he, ite_true]
      grind
  · have hl : n - 1 = 2*k := by omega
    have hh : n / 2 = k := by omega
    have he : n % 2 ≠ 0 := by omega
    simp only [series, hl, hh, ite_eq_right he, Nat.add_sub_cancel_left, Nat.mul_assoc, Nat.mul_div_cancel_left _ (by decide : 0 < 2)]
    grind

/-- The exact trip count of an inclusive ascending interval. -/
def turns (first last stride : Nat) :=
  if last < first then 0 else (last - first) / stride + 1

theorem reaches (a b d i : Nat) (hd : 0 < d) :
    i < turns a b d ↔ a + i*d ≤ b := by
  unfold turns
  split
  · omega
  · rw [Nat.lt_succ_iff, Nat.le_div_iff_mul_le hd]
    omega

theorem bounded (a b d : Nat) (hd : 0 < d) :
    total a d (turns a b d) ≤ turns a b d * b := by
  suffices ∀ n, n ≤ turns a b d → total a d n ≤ n * b from this _ (Nat.le_refl _)
  intro n
  induction n with
  | zero => simp [total]
  | succ n ih =>
    intro h
    rw [total, Nat.succ_mul]
    exact Nat.add_le_add (ih (by omega)) ((reaches a b d n hd).mp h)

theorem fits (a b d start limit : Nat) (hd : 0 < d) (hs : start ≤ limit)
    (budget : 0 < turns a b d → b ≤ (limit - start) / turns a b d) :
    start + total a d (turns a b d) ≤ limit := by
  by_cases h : 0 < turns a b d
  · have hlim := (Nat.le_div_iff_mul_le h).mp (budget h)
    rw [Nat.mul_comm] at hlim
    have := bounded a b d hd
    omega
  · rw [show turns a b d = 0 by omega, total, Nat.add_zero]
    exact hs


def loop (stride : Nat) : Prog :=
  [.ite (.op .le [.var 0, .var 1])
    (.call 0 [.op .add [.var 0, .lit (.int stride)], .var 1, .op .add [.var 2, .var 0]]) (.var 2)]

def args (i b s : Nat) : List Val := [.int i, .int b, .int s]

theorem prefixBound (a d i n : Nat) (hi : i ≤ n) : total a d i ≤ total a d n := by
  induction n with
  | zero => simp [show i = 0 by omega]
  | succ n ih =>
    by_cases h : i = n + 1
    · exact h ▸ Nat.le_refl _
    · have := ih (by omega)
      rw [total]
      omega

theorem answer (M : Model) (a b d s : Nat) (hd : 0 < d) (bd : b + d ≤ 2^53)
    (cap : s + total a d (turns a b d) < 2^47) (h : Heap) (v : Val) (h' : Heap)
    (fuel i c : Nat) (hi : i ≤ turns a b d)
    (hr : run M (loop d) fuel 0 (args (a+i*d) b (s + total a d i)) h = some (v,h',c)) :
    v = .int (s + total a d (turns a b d) : Nat) ∧ h' = h := by
  induction fuel generalizing i c with
  | zero => simp [run] at hr
  | succ fuel ih =>
    by_cases more : i < turns a b d
    · have step := (reaches a b d i hd).mp more
      have le : (↑(a + i*d) : Int) ≤ b := by omega
      have bound := prefixBound a d (i+1) (turns a b d) more
      rw [total] at bound
      simp only [run, loop, args, ev, evs, apply, bit, truthy, List.getElem?_cons_zero,
        List.getElem?_cons_succ, Option.bind_some, le, ite_true] at hr
      rw [wrap_id (by omega) (by omega), wrap_id (by omega) (by omega)] at hr
      simp [Option.bind_eq_some_iff] at hr
      obtain ⟨_, _, _, ⟨_, _, c', hr, rfl, rfl, rfl⟩, rfl, rfl, rfl⟩ := hr
      apply ih (i+1) c' more
      simpa [args, loop, total, Nat.add_mul, Int.add_assoc] using hr
    · have stop := mt (reaches a b d i hd).mpr more
      have le : ¬ (↑(a + i*d) : Int) ≤ b := by omega
      simp only [run, loop, args, ev, evs, apply, bit, truthy, List.getElem?_cons_zero,
        List.getElem?_cons_succ, Option.bind_some, le, ite_false] at hr
      simp at hr
      rw [show i = turns a b d by omega] at hr
      exact ⟨by simpa using hr.1.symm, hr.2.1.symm⟩

def row (a b s : Nat) : Row :=
  { f := 0, g := 0, args := fun _ xs ys => xs = [] ∧ ys = args a b s }

theorem folded (a b d s result : Nat) (hd : 0 < d) (bd : b + d ≤ 2^53)
    (initial : s ≤ 2^47 - 1) (budget : 0 < turns a b d → b ≤ (2^47 - 1 - s) / turns a b d)
    (value : result = s + series a (a + (turns a b d - 1)*d) (turns a b d)) :
    Jones [.lit (.int result)] (loop d) (row a b s) {} := by
  rw [exact] at value
  have cap := fits a b d s _ hd initial budget
  intro M xs ys h n v h' c inputs runT
  obtain ⟨rfl, rfl⟩ := inputs
  have ha := answer M a b d s hd bd (by omega) h v h' n 0 c (Nat.zero_le _) (by simpa [total, row] using runT)
  refine ⟨1, .int result, h, 0, ?_, ?_, Nat.zero_le _⟩
  · rfl
  · exact ⟨by rw [value, ha.1], ha.2.symm⟩

end Progression

namespace Fixed
inductive Bin
  | add | mul | div
  deriving DecidableEq, Repr

def Bin.op : Bin → Op
  | .add => .fadd
  | .mul => .fmul
  | .div => .fdiv

inductive Body
  | input
  | lit (x : Normal)
  | bin (op : Bin) (a b : Body)
  deriving Repr

def Body.eval (x : Normal) : Body → Option Normal
  | .input => some x
  | .lit y => if y.valid then some y else none
  | .bin op a b => do
      let u ← a.eval x
      let v ← b.eval x
      match op with
      | .add => Normal.add u v
      | .mul => Normal.mul u v
      | .div => Normal.div u v

def Body.term (slot : Nat) : Body → E
  | .input => .var slot
  | .lit x => .lit (.normal x)
  | .bin op a b => .op op.op [a.term slot, b.term slot]

def args (i : Nat) (x : Normal) : List Val := [.int i, .normal x]

theorem eval_ok (M : Model) (C : Calls) (env : List Val) (slot : Nat) (x : Normal) (h : Heap)
    (input : env[slot]? = some (.normal x))
    (b : Body) (y : Normal) (ok : b.eval x = some y) :
    ∃ c, ev M C (b.term slot) env h = some (.normal y, h, c) := by
  induction b generalizing y with
  | input =>
      simp [Body.eval] at ok
      subst y
      exact ⟨0, by simp [Body.term, input, ev]⟩
  | lit z =>
      simp only [Body.eval] at ok
      split at ok
      · simp only [Option.some.injEq] at ok
        subst y
        exact ⟨0, by simp [Body.term, ev]⟩
      · contradiction
  | bin op a b ihA ihB =>
      simp only [Body.eval, Option.bind_eq_bind] at ok
      cases ha : a.eval x with
      | none => simp [ha] at ok
      | some u =>
        cases hb : b.eval x with
        | none => simp [ha, hb] at ok
        | some v =>
          simp [ha, hb] at ok
          obtain ⟨ca, ea⟩ := ihA u ha
          obtain ⟨cb, eb⟩ := ihB v hb
          refine ⟨ca + (cb + 0) + 1, ?_⟩
          cases op <;> simp only [Body.term, ev, evs, ea, eb, Bin.op, Option.bind_some, apply] <;>
            simp_all only [Option.map_some, Option.bind_some]

/-- Check a finite prefix and one more step at the proposed fixed point. -/
def reaches (b : Body) (y : Normal) : Nat → Normal → Bool
  | 0, x => decide (x = y ∧ b.eval x = some y)
  | k+1, x => match b.eval x with
    | some z => reaches b y k z
    | none => false

theorem advance {b : Body} {x y : Normal} {k : Nat} (ok : reaches b y k x = true) :
    ∃ z, b.eval x = some z ∧ reaches b y (k-1) z = true := by
  cases k with
  | zero =>
    simp [reaches] at ok
    rcases ok with ⟨rfl, h⟩
    exact ⟨_, h, by simp [reaches, h]⟩
  | succ k =>
    simp only [reaches] at ok
    split at ok
    · exact ⟨_, by assumption, ok⟩
    · contradiction

def loop (b : Body) (n : Nat) (out : E := .var 1) : Prog :=
  [.ite (.op .lt [.var 0, .lit (.int n)])
    (.call 0 [.op .add [.var 0, .lit (.int 1)], b.term 1]) out]

theorem answer (M : Model) (b : Body) (n : Nat) (bd : n ≤ 2^53)
    (h : Heap) (v : Val) (h' : Heap) (y : Normal) (fuel i c k : Nat) (x : Normal)
    (hi : i+k ≤ n) (ok : reaches b y k x = true)
    (out : E) (result : Val)
    (finish : ∀ (C : Calls) (j : Nat), ∃ cost, ev M C out (args j y) h = some (result,h,cost))
    (hr : run M (loop b n out) fuel 0 (args i x) h = some (v,h',c)) :
    v = result ∧ h' = h := by
  induction fuel generalizing i c k x with
  | zero => simp [run] at hr
  | succ fuel ih =>
    by_cases more : i < n
    · have lt : (i : Int) < n := by omega
      obtain ⟨z, step, next⟩ := advance ok
      obtain ⟨cost, he⟩ := eval_ok M (run M (loop b n out) fuel) (args i x) 1 x h rfl b z step
      unfold args loop at he
      simp only [run, loop, args, ev, evs, apply, bit, truthy, List.getElem?_cons_zero,
        Option.bind_some, lt, ite_true, he] at hr
      rw [wrap_id (by omega) (by omega)] at hr
      simp [Option.bind_eq_some_iff] at hr
      obtain ⟨_, _, _, ⟨_, _, c', hr, rfl, rfl, rfl⟩, rfl, rfl, rfl⟩ := hr
      apply ih (i+1) c' (k-1) z (by omega) next
      simpa [args, loop] using hr
    · have lt : ¬ (i : Int) < n := by omega
      rw [show k = 0 by omega] at ok
      simp [reaches] at ok
      obtain ⟨cost, he⟩ := finish (run M (loop b n out) fuel) i
      unfold args loop at he
      simp [run, loop, args, ev, evs, apply, bit, truthy, lt, ok.1, he] at hr
      exact ⟨hr.1.symm, hr.2.1.symm⟩

def row (x : Normal) : Row :=
  { f := 0, g := 0, args := fun _ xs ys => xs = [] ∧ ys = args 0 x }

theorem folded (b : Body) (n k : Nat) (x y : Normal)
    (bd : n ≤ 2^53) (hi : k ≤ n) (_hx : x.valid = true) (_hy : y.valid = true)
    (ok : reaches b y k x = true) :
    Jones [.lit (.normal y)] (loop b n) (row x) {} := by
  intro M xs ys h fuel v h' c inputs runT
  obtain ⟨rfl, rfl⟩ := inputs
  have ha := answer M b n bd h v h' y fuel 0 c k x (by omega) ok (.var 1) (.normal y) (fun _ _ => ⟨0, rfl⟩) runT
  exact ⟨1, .normal y, h, 0, rfl, ⟨ha.1.symm, ha.2.symm⟩, Nat.zero_le _⟩

def iterateBody (b : Body) : Nat → Normal → Normal
  | 0, x => x
  | k+1, x => iterateBody b k ((b.eval x).getD x)

/-- End the arithmetic proof at the exact binary64 argument of a dynamic
    call. No assumption about the value of the callee or its result. -/
def productExit (scale : Normal) : E :=
  .op .fmul [.lit (.normal scale), .var 1]

theorem product (b : Body) (n k : Nat) (x y scale arg : Normal)
    (bd : n ≤ 2^53) (hi : k ≤ n) (_hx : x.valid = true) (_hy : y.valid = true)
    (_hs : scale.valid = true) (ok : reaches b y k x = true)
    (value : scale.mul y = some arg) :
    Jones [.lit (.normal arg)] (loop b n (productExit scale)) (row x) {} := by
  intro M xs ys h fuel v h' c inputs runT
  obtain ⟨rfl, rfl⟩ := inputs
  have finish : ∀ (C : Calls) (j : Nat), ∃ cost,
      ev M C (productExit scale) (args j y) h = some (.normal arg,h,cost) := by
    intro C j
    exact ⟨1, by simp [productExit, ev, evs, args, apply, value]⟩
  have ha := answer M b n bd h v h' y fuel 0 c k x (by omega) ok _ _ finish runT
  exact ⟨1, .normal arg, h, 0, rfl, ⟨ha.1.symm, ha.2.symm⟩, Nat.zero_le _⟩

def scaledExit (scale : Normal) : E :=
  .op .f2i [productExit scale]

/-- Compare the floating printer argument with the integral result exactly,
    including the fractional bits discarded by an ordinary truncation. -/
def scaledRow (x : Normal) : Row :=
  { row x with ans := fun _ v h w h' => h' = h ∧
      ∃ (z : Nat) (a : Normal), v = .int z ∧ w = .normal a ∧ a.valid = true ∧
        a.mant * 2^a.power.toNat = z * 2^(-a.power).toNat }

/-- A tail loop returns through its pure continuation exactly once. Check the
    rounded product and truncation, including the actual literal at the printer. -/
theorem scaled (b : Body) (n k : Nat) (x y scale printed : Normal) (z : Nat)
    (bd : n ≤ 2^53) (hi : k ≤ n) (_hx : x.valid = true) (_hy : y.valid = true)
    (_hs : scale.valid = true) (ok : reaches b y k x = true)
    (value : (scale.mul y).bind Normal.trunc = some (Int.ofNat z))
    (valid : printed.valid = true)
    (exactValue : printed.mant * 2^printed.power.toNat = z * 2^(-printed.power).toNat) :
    Jones [.lit (.normal printed)] (loop b n (scaledExit scale)) (scaledRow x) {} := by
  intro M xs ys h fuel v h' c inputs runT
  obtain ⟨rfl, rfl⟩ := inputs
  have finish : ∀ (C : Calls) (j : Nat), ∃ cost,
      ev M C (scaledExit scale) (args j y) h = some (.int z,h,cost) := by
    obtain ⟨product, hp, hz⟩ := Option.bind_eq_some_iff.mp value
    intro C j
    exact ⟨2, by simp [scaledExit, productExit, ev, evs, args, apply, hp, hz]⟩
  have ha := answer M b n bd h v h' y fuel 0 c k x (by omega) ok _ _ finish runT
  exact ⟨1, .normal printed, h, 0, rfl,
    ⟨ha.2.symm, z, printed, ha.1, rfl, valid, exactValue⟩, Nat.zero_le _⟩


/-- A countdown carries the value first and tests for fewer than one
    remaining step. The prefix and fixed point are shared with ascending loops. -/
def countdown (b : Body) : Prog :=
  [.ite (.op .lt [.var 1, .lit (.int 1)]) (.var 0)
    (.call 0 [b.term 0, .op .sub [.var 1, .lit (.int 1)]])]

def remaining (n : Nat) (x : Normal) : List Val := [.normal x, .int n]

theorem downAnswer (M : Model) (b : Body) (h : Heap) (v : Val) (h' : Heap) (y : Normal)
    (fuel n c k : Nat) (x : Normal) (bd : n ≤ 2^53) (hi : k ≤ n) (ok : reaches b y k x = true)
    (hr : run M (countdown b) fuel 0 (remaining n x) h = some (v,h',c)) :
    v = .normal y ∧ h' = h := by
  induction fuel generalizing n c k x with
  | zero => simp [run] at hr
  | succ fuel ih =>
    cases n with
    | zero =>
      rw [show k = 0 by omega] at ok
      simp [reaches] at ok
      simp [run, countdown, remaining, ev, evs, apply, bit, truthy, ok.1] at hr
      exact ⟨hr.1.symm, hr.2.1.symm⟩
    | succ n =>
      obtain ⟨z, step, next⟩ := advance ok
      obtain ⟨cost, he⟩ := eval_ok M (run M (countdown b) fuel) (remaining (n+1) x) 0 x h rfl b z step
      unfold remaining countdown at he
      have lt : ¬ ((n+1 : Nat) : Int) < 1 := by omega
      simp only [run, countdown, remaining, ev, evs, apply, bit, truthy, List.getElem?_cons_zero,
        List.getElem?_cons_succ, Option.bind_some, lt, ite_false, he] at hr
      rw [wrap_id (by omega) (by omega)] at hr
      simp [Option.bind_eq_some_iff] at hr
      obtain ⟨_, _, _, ⟨_, _, c', hr, rfl, rfl, rfl⟩, rfl, rfl, rfl⟩ := hr
      apply ih n c' (k-1) z (by omega) (by omega) next
      simpa [remaining, countdown] using hr

def downRow (n : Nat) (x : Normal) : Row :=
  { f := 0, g := 0, args := fun _ xs ys => xs = [] ∧ ys = remaining n x }

theorem foldedDown (b : Body) (n k : Nat) (x y : Normal)
    (bd : n ≤ 2^53) (hi : k ≤ n) (_hx : x.valid = true) (_hy : y.valid = true)
    (ok : reaches b y k x = true) :
    Jones [.lit (.normal y)] (countdown b) (downRow n x) {} := by
  intro M xs ys h fuel v h' c inputs runT
  obtain ⟨rfl, rfl⟩ := inputs
  have ha := downAnswer M b h v h' y fuel n c k x bd hi ok runT
  exact ⟨1, .normal y, h, 0, rfl, ⟨ha.1.symm, ha.2.symm⟩, Nat.zero_le _⟩

end Fixed

/-! A closed countdown may inline a cycle of tail calls. After the first
    positive argument, each decrement immediately tests the next phase's
    base case. Relate each suffix of the fused expression to that phase.
    Each jump or inline step costs at most the corresponding source step. -/
namespace Cycle

def test : E := .op .eq [.var 0, .lit (.int 0)]
def dec : E := .op .sub [.var 0, .lit (.int 1)]
def branch (a : Int) (j : Nat) : E := .ite test (.lit (.int a)) (.call j [dec])
def fused (b : Int) (tail : E) : E := .lete dec (.ite test (.lit (.int b)) tail)

def Valid (T : Prog) (root : E) (rows : List (Nat × E)) : Prop :=
  ∀ i e, (i,e) ∈ rows → ∃ j a b k next, T[i]? = some (branch a j) ∧
    T[j]? = some (branch b k) ∧ (j,next) ∈ rows ∧
    (e = fused b next ∨ (next = root ∧ e = fused b (.call 0 [.var 0])))

theorem simulate {T root rows} (ok : Valid T root rows) (M : Model) (h : Heap)
    (fuel i n : Nat) (e : E) (xs : List Val) (v : Val) (h' : Heap) (c : Nat)
    (mem : (i,e) ∈ rows) (bd : n+1 < 2^47)
    (hr : run M T fuel i [.int (n+1)] h = some (v,h',c)) :
    ∃ d, ev M (run M [root] fuel) e (.int (n+1) :: xs) h = some (v,h',d) ∧ d ≤ c := by
  induction fuel generalizing i n e xs c with
  | zero => simp [run] at hr
  | succ fuel ih =>
    obtain ⟨j,a,b,k,next,ti,tj,member,shape⟩ := ok i e mem
    have w : wrap n = n := wrap_id (by omega) (by omega)
    have nz : (n : Int) + 1 ≠ 0 := by omega
    simp [run, ti, branch, dec, test, ev, evs, apply, bit, truthy, nz, w, Option.bind_eq_some_iff] at hr
    obtain ⟨_, _, _, ⟨_, _, d, child, rfl, rfl, rfl⟩, rfl, rfl, rfl⟩ := hr
    cases n with
    | zero =>
      cases fuel with
      | zero => simp [run] at child
      | succ fuel =>
        simp [run, tj, branch, test, ev, evs, apply, bit, truthy] at child
        obtain ⟨rfl, rfl, rfl⟩ := child
        rcases shape with rfl | ⟨_, rfl⟩ <;>
          exact ⟨3, by simp [fused, dec, test, ev, evs, apply, bit, truthy, wrap], by decide⟩
    | succ n =>
      rw [Int.natCast_succ] at child w
      obtain ⟨d', step, cost⟩ := ih j n next (.int ((n : Int)+1+1) :: xs) d member (by omega) child
      have pos : (n : Int) + 1 ≠ 0 := by omega
      rcases shape with rfl | ⟨rfl, rfl⟩
      · have more := ev_mono (run_step fuel) _ _ _ _ step
        refine ⟨1 + (1 + d' + 1), ?_, by omega⟩
        simp [fused, dec, test, ev, evs, apply, bit, truthy, w, pos, more]
      · obtain ⟨d'', last, cost'⟩ := ih j n next [] d member (by omega) child
        refine ⟨1 + (1 + (0 + d'' + 1) + 1), ?_, by omega⟩
        simp [fused, dec, test, ev, evs, apply, bit, truthy, w, pos, run, last]

def entry (n : Nat) : Row :=
  { f := 0, g := 0, args := fun _ xs ys => xs = [.int n] ∧ ys = [.int n] }

theorem rotated {T root rows} (ok : Valid T root rows) (first : (0,root) ∈ rows)
    (n : Nat) (pos : 0 < n) (bd : n < 2^47) :
    Jones [root] T (entry n) {} := by
  intro M xs ys h fuel v h' c inputs hr
  obtain ⟨rfl,rfl⟩ := inputs
  cases n with
  | zero => omega
  | succ n =>
    rw [Int.natCast_succ] at hr ⊢
    obtain ⟨d, step, cost⟩ := simulate ok M h fuel 0 n root [] v h' c first bd hr
    exact ⟨fuel+1, v, h', d, by simpa [entry, run] using step, ⟨rfl,rfl⟩, by simpa [Slack.over] using cost⟩

end Cycle

/-! Closed arithmetic kernels. The sample only proposes witnesses. Both
    reductions must hold definitionally for every model and initial heap.
    Monotonicity makes the reference answer independent of its fuel. -/
namespace Closed
def sample (P : Prog) (n : Val) (fuel : Nat) : Val × Nat :=
  match run ⟨fun _ _ => none, fun _ => .other 0⟩ P fuel 0 [n] (fun _ _ => .other 0) with
  | some (v, _, c) => (v,c)
  | none => (.other 0,0)

def entry (r t : Val) : Row :=
  { f := 0, g := 0, args := fun _ xs ys => xs = [r] ∧ ys = [t] }

theorem checked (R T : Prog) (r t : Val) (fuel : Nat)
    (ref : ∀ M h, run M T fuel 0 [t] h = some ((sample T t fuel).1,h,(sample T t fuel).2))
    (res : ∀ M h, run M R fuel 0 [r] h = some ((sample R r fuel).1,h,(sample R r fuel).2))
    (same : (sample R r fuel).1 = (sample T t fuel).1)
    (cost : (sample R r fuel).2 ≤ (sample T t fuel).2) :
    Jones R T (entry r t) {} := by
  intro M as bs h m v h' c args hr
  obtain ⟨rfl,rfl⟩ := args
  have eq := (run_le (Nat.le_max_left m fuel) _ _ _ _ hr).symm.trans
    (run_le (Nat.le_max_right m fuel) _ _ _ _ (ref M h))
  simp only [Option.some.injEq, Prod.mk.injEq] at eq
  obtain ⟨rfl,rfl,rfl⟩ := eq
  exact ⟨fuel, _, _, _, res M h', ⟨same,rfl⟩, by simpa [Slack.over] using cost⟩
end Closed

namespace Join

/-- Move the continuation of an inner fold into its terminal branch.
    The initial accumulator, both tests and each update are arbitrary
    expressions whose evaluation does not depend on the call table. -/
structure Fold where
  outer : E
  inner : E
  first : Val
  seed : E
  update : E

def Local (e : E) : Prop := ∀ M C D env h, ev M C e env h = ev M D e env h

structure LocalSteps (p : Fold) : Prop where
  outer : Local p.outer
  inner : Local p.inner
  seed : Local p.seed
  update : Local p.update

def bump (i : Nat) := E.op .add [.var i, .lit (.int 1)]
def beginRow (p : Fold) := E.call 1 [.lit p.first, .var 0, p.seed]
def advance (p : Fold) := E.lete p.update (.call 1 [bump 1, .var 2, .var 0])

def direct (p : Fold) : Prog :=
  [.ite p.outer (.call 0 [bump 0, beginRow p]) (.var 1),
   .ite p.inner (advance p) (.var 2)]
def joined (p : Fold) : Prog :=
  [.ite p.outer (beginRow p) (.var 1),
   .ite p.inner (advance p) (.call 0 [bump 1, .var 2])]

theorem inner {p : Fold} (loc : LocalSteps p) (M : Model) (i next : Val)
    (inc : apply M .add [i, .int 1] = some next)
    (n : Nat) (j s : Val) (h : Heap) (v : Val) (h' : Heap) (cost : Nat)
    (hr : run M (direct p) n 1 [j,i,s] h = some (v,h',cost))
    (m : Nat) (w : Val) (h'' : Heap) (c : Nat)
    (cont : run M (joined p) m 0 [next,v] h' = some (w,h'',c)) :
    run M (joined p) (m+n) 1 [j,i,s] h = some (w,h'',cost+c+2) := by
  induction n generalizing j s h cost with
  | zero => simp [run] at hr
  | succ n ih =>
    rw [run] at hr
    rw [← Nat.add_assoc, run]
    simp only [show (direct p)[1]? = some (.ite p.inner (advance p) (.var 2)) from rfl,
      show (joined p)[1]? = some (.ite p.inner (advance p) (.call 0 [bump 1, .var 2])) from rfl,
      Option.bind_some, ev, List.getElem?_cons_succ, List.getElem?_cons_zero] at hr ⊢
    rw [loc.inner M _ (run M (direct p) n)]
    cases ht : ev M (run M (direct p) n) p.inner [j,i,s] h with
    | none => simp [ht] at hr
    | some a =>
      obtain ⟨flag,h₀,c₀⟩ := a
      by_cases b : truthy flag = true
      · rcases hu : ev M (run M (direct p) n) p.update [j,i,s] h₀ with _ | ⟨x,h₁,c₁⟩
        · simp [ht,b,advance,ev,hu] at hr
        cases hj : apply M .add [j, .int 1] with
        | none => simp [ht,b,advance,bump,ev,evs,hj] at hr
        | some j' =>
          rcases hx : run M (direct p) n 1 [j',i,x] h₁ with _ | ⟨z,h₂,c₂⟩ <;>
            simp [ht,b,advance,bump,ev,evs,hu,hj,hx] at hr
          obtain ⟨rfl,rfl,rfl⟩ := hr
          have u := (loc.update M (run M (joined p) (m+n)) _ _ _).trans hu
          simp [b, advance, bump, ev, evs, u, hj, ih _ _ _ _ hx]
          try omega
      · simp [ht,b] at hr
        obtain ⟨rfl,rfl,rfl⟩ := hr
        have cont' := run_le (Nat.le_add_right m n) _ _ _ _ cont
        simp [b, bump, ev, evs, inc, cont']
        try omega
theorem outer {p : Fold} (loc : LocalSteps p) (M : Model)
    (n : Nat) (i s : Val) (h : Heap) (v : Val) (h' : Heap) (cost : Nat)
    (hr : run M (direct p) n 0 [i,s] h = some (v,h',cost)) :
    ∃ m, run M (joined p) m 0 [i,s] h = some (v,h',cost) := by
  induction n generalizing i s h cost with
  | zero => simp [run] at hr
  | succ n ih =>
    rw [run] at hr
    simp only [show (direct p)[0]? = some (.ite p.outer (.call 0 [bump 0, beginRow p]) (.var 1)) from rfl,
      Option.bind_some, ev] at hr
    have root (m : Nat) : run M (joined p) (m+1) 0 [i,s] h =
        ev M (run M (joined p) m) (.ite p.outer (beginRow p) (.var 1)) [i,s] h := rfl
    rcases ht : ev M (run M (direct p) n) p.outer [i,s] h with _ | ⟨flag,h₀,c₀⟩
    · simp [ht] at hr
    by_cases b : truthy flag = true
    · rcases hi : apply M .add [i, .int 1] with _ | next
      · simp [ht,b,bump,evs,ev,hi] at hr
      rcases hs : ev M (run M (direct p) n) p.seed [i,s] h₀ with _ | ⟨x,h₁,c₁⟩
      · simp [ht,b,bump,beginRow,evs,ev,hi,hs] at hr
      rcases hx : run M (direct p) n 1 [p.first,i,x] h₁ with _ | ⟨z,h₂,c₂⟩
      · simp [ht,b,bump,beginRow,evs,ev,hi,hs,hx] at hr
      rcases hy : run M (direct p) n 0 [next,z] h₂ with _ | ⟨w,h₃,c₃⟩ <;>
        simp [ht,b,bump,beginRow,evs,ev,hi,hs,hx,hy] at hr
      obtain ⟨rfl,rfl,rfl⟩ := hr
      obtain ⟨m,cont⟩ := ih _ _ _ _ hy
      have join := inner loc M i next hi n _ _ _ _ _ _ hx m _ _ _ cont
      refine ⟨m+n+1, ?_⟩
      rw [root]
      have t := (loc.outer M (run M (joined p) (m+n)) _ _ _).trans ht
      have u := (loc.seed M (run M (joined p) (m+n)) _ _ _).trans hs
      simp [ev,evs,t,b,beginRow,u,join]
      try omega
    · refine ⟨1, ?_⟩
      rw [root 0]
      have t := (loc.outer M (run M (joined p) 0) _ _ _).trans ht
      simpa [ev,t,ht,b] using hr

theorem transfer {p : Fold} (loc : LocalSteps p) {T row}
    (base : Jones (direct p) T row {}) (entry : row.f = 0)
    (args : ∀ M xs ys, row.args M xs ys → ∃ i s, xs = [i,s]) :
    Jones (joined p) T row {} := by
  intro M xs ys h n v h' cost inputs hr
  obtain ⟨i,s,rfl⟩ := args M xs ys inputs
  obtain ⟨fuel,w,h₂,c,hd,ans,le⟩ := base M _ _ _ _ _ _ _ inputs hr
  rw [entry] at hd ⊢
  obtain ⟨m,hj⟩ := outer loc M _ _ _ _ _ _ _ hd
  exact ⟨m,w,h₂,c,hj,ans,le⟩
end Join
end Jones
