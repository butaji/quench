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

inductive Val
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
  | poll                 -- (gc-point)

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

/-- Integer operations stop on anything but integers, as the kernel does. -/
def apply (M : Model) : Op → List Val → Option Val
  | .add, [.int a, .int b] => some (.int (wrap (a + b)))
  | .sub, [.int a, .int b] => some (.int (wrap (a - b)))
  | .and, [.int a, .int b] => some (.int (band a b))
  | .eq, [.int a, .int b] => some (bit (a = b))
  | .le, [.int a, .int b] => some (bit (a ≤ b))
  | .lt, [.int a, .int b] => some (bit (a < b))
  | .add, _ | .sub, _ | .and, _ | .eq, _ | .le, _ | .lt, _ => none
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
  args : List Val → List Val → Prop                              -- arguments of `f`, arguments of `g`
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
    row.args as bs → run M T n row.g bs h = some (v, h₁, c) →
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

def Meets (rows : List Row) (CR CT : Calls) : Prop :=
  ∀ row ∈ rows, ∀ as bs h v h₁ c, row.args as bs → CT row.g bs h = some (v, h₁, c) →
    ∃ w h₂ c', CR row.f as h = some (w, h₂, c') ∧ row.ans as v h₁ w h₂ ∧ c' ≤ c + row.once

/-- When each body meets its row under calls that meet theirs, the programs meet at every depth. -/
theorem in_step {R T} (rows : List Row)
    (step : ∀ M CR CT, Meets rows CR CT →
      Meets rows (fun f as h => R[f]?.bind fun b => ev M CR b as h) (fun f as h => T[f]?.bind fun b => ev M CT b as h)) :
    ∀ row ∈ rows, Jones R T row { once := row.once } := by
  have all (M) : ∀ n, Meets rows (run M R n) (run M T n) := by
    intro n
    induction n with
    | zero => exact fun _ _ _ _ _ _ _ _ _ h => by simp [run] at h
    | succ n ih => exact step M _ _ ih
  intro row hr M as bs h n v h₁ c ha ht
  obtain ⟨w, h₂, c', hw, hans, hc⟩ := all M n row hr as bs h v h₁ c ha ht
  exact ⟨n, w, h₂, c', hw, hans, by simp [Slack.over]; omega⟩

/-! ## Rule 2: a counted loop cut into pieces of 4096 passes, with a safepoint between them -/

/-- `piece g b` runs passes `i` to `e` of body `b`; parameters `i e s`. -/
def piece (g : Nat) (b : E) : E :=
  .lete b (.ite (.op .eq [.var 1, .var 2]) (.var 0) (.call g [.op .add [.var 1, .lit (.int 1)], .var 2, .var 0]))
/-- `pieces f g n` runs passes `i` to `n`; parameters `i s`. -/
def pieces (f g : Nat) (n : Int) : E :=
  .lete (.op .eq [.op .and [.op .sub [.lit (.int n), .var 0], .lit (.int (-4096))], .lit (.int 0)])
  (.lete (.ite (.var 0) (.lit (.int n)) (.op .add [.var 1, .lit (.int 4095)]))
  (.lete (.call g [.var 2, .var 0, .var 3])
  (.ite (.var 2) (.var 0) (.lete .poll (.call f [.op .add [.var 2, .lit (.int 1)], .var 1])))))

theorem wrap_id {n : Int} (h : -2 ^ 62 ≤ n) (h' : n ≤ 2 ^ 62) : wrap n = n := by
  unfold wrap; rw [Int.bmod_def]; omega

theorem last_piece {n : Int} (h : 0 ≤ n) (h' : n ≤ 2 ^ 62) :
    band n (-4096) = 0 ↔ n < 4096 := by
  unfold band
  obtain ⟨m, rfl⟩ := Int.eq_ofNat_of_zero_le h
  have hm : m < 2 ^ 64 := by omega
  have key : (BitVec.ofInt 64 (m : Int) &&& BitVec.ofInt 64 (-4096)) = BitVec.ofNat 64 (m / 4096 * 4096) := by
    apply BitVec.eq_of_getLsbD_eq
    intro i hi
    have e : BitVec.ofInt 64 (-4096) = ~~~ BitVec.ofNat 64 (2 ^ 12 - 1) := by decide
    have p : m / 4096 * 4096 = (m >>> 12) <<< 12 := by simp [Nat.shiftRight_eq_div_pow, Nat.shiftLeft_eq]
    rw [e, p]
    simp only [BitVec.getLsbD_and, BitVec.getLsbD_not, BitVec.getLsbD_ofNat, BitVec.ofInt_natCast,
      Nat.testBit_shiftLeft, Nat.testBit_shiftRight, Nat.testBit_two_pow_sub_one, hi, decide_true, Bool.true_and]
    by_cases q : i < 12
    · simp [q, Nat.not_le.mpr q]
    · have : 12 + (i - 12) = i := by omega
      simp [q, Nat.not_lt.mp q, this]
  rw [key, ← BitVec.toInt_zero (w := 64), BitVec.toInt_inj, ← BitVec.toNat_inj]
  simp only [BitVec.toNat_ofNat]
  omega

/-- What rule 2 asks of the program: the loop `w` on `at i s` is pass `i` with `s` carried in. -/
structure Counted (M : Model) (T : Prog) (w : Nat) (b : E) (lo n : Int) (at_ : Int → Val → List Val) : Prop where
  low : 0 ≤ lo
  high : n ≤ 2 ^ 61
  pass : ∀ CT i s h r, lo ≤ i → i ≤ n → (T[w]?.bind fun t => ev M CT t (at_ i s) h) = some r →
    ∃ s' cb v h' c c', (∀ CR e, ev M CR b [.int i, .int e, s] h = some (s', h, cb)) ∧
      CT w (at_ (i + 1) s') h = some (v, h', c) ∧ r = (v, h', c') ∧ c + cb + 4 ≤ c'
  stop : ∀ CT s h r, (T[w]?.bind fun t => ev M CT t (at_ (n + 1) s) h) = some r → ∃ c, r = (s, h, c)

section
variable {M : Model} {R T : Prog} {f g w : Nat} {b : E} {lo n : Int} {at_ : Int → Val → List Val}

theorem one_piece (hg : R[g]? = some (piece g b)) (k : Counted M T w b lo n at_) (e : Int) (he : e ≤ n) :
    ∀ (d : Nat) (i : Int) (s : Val) (h : Heap) (m : Nat) v h' c, e - i = d → lo ≤ i →
      run M T m w (at_ i s) h = some (v, h', c) →
      ∃ s' c₂ m', m' < m ∧ run M T m' w (at_ (e + 1) s') h = some (v, h', c₂) ∧
        ∃ N cg, run M R N g [.int i, .int e, s] h = some (s', h, cg) ∧ cg + 2 + c₂ ≤ c ∧ 4 * (d + 1) + c₂ ≤ c := by
  intro d
  induction d with
  | zero =>
    intro i s h m v h' c hd hi hr
    cases m with
    | zero => simp [run] at hr
    | succ m =>
      obtain ⟨s', cb, v', h₂, c₂, ct, hb, hc, hv, hct⟩ := k.pass _ i s h _ hi (by omega) hr
      cases hv
      have : i = e := by omega
      subst this
      refine ⟨s', c₂, m, by omega, hc, 1, cb + 2, ?_, by omega, by omega⟩
      simp [run, hg, piece, ev, evs, hb, apply, bit, truthy]
  | succ d ih =>
    intro i s h m v h' c hd hi hr
    cases m with
    | zero => simp [run] at hr
    | succ m =>
      obtain ⟨s', cb, v', h₂, c₂, ct, hb, hc, hv, hct⟩ := k.pass _ i s h _ hi (by omega) hr
      cases hv
      obtain ⟨s'', c₃, m', hm, hr', N, cg, hg', h1, h2⟩ := ih (i + 1) s' h m _ _ _ (by omega) (by omega) hc
      refine ⟨s'', c₃, m', by omega, hr', N + 1, cb + 4 + cg, ?_, by omega, by omega⟩
      have ne : ¬ i = e := by omega
      have hl := k.low; have hh := k.high
      have hw : wrap (i + 1) = i + 1 := wrap_id (by omega) (by omega)
      simp [run, hg, piece, ev, evs, hb, apply, bit, truthy, ne, hw, hg']
      omega

theorem all_pieces (hf : R[f]? = some (pieces f g n)) (hg : R[g]? = some (piece g b))
    (k : Counted M T w b lo n at_) : ∀ (m : Nat) (i : Int) (s : Val) (h : Heap) v h' c, lo ≤ i → i ≤ n →
      run M T m w (at_ i s) h = some (v, h', c) →
      ∃ N c', run M R N f [.int i, s] h = some (v, h, c') ∧ c' ≤ c + 4 + 8 * (c / 16384) := by
  intro m
  induction m using Nat.strongRecOn with
  | ind m ih =>
  intro i s h v h' c hi hn hr
  have hl := k.low; have hh := k.high
  have hw : wrap (n - i) = n - i := wrap_id (by omega) (by omega)
  have hlast := last_piece (n := n - i) (by omega) (by omega)
  by_cases q : n - i < 4096
  · obtain ⟨s', c₂, m', hm, hr', N, cg, hg', h1, h2⟩ :=
      one_piece hg k n (by omega) (n - i).toNat i s h m v h' c (by omega) hi hr
    cases m' with
    | zero => simp [run] at hr'
    | succ m' =>
      obtain ⟨cx, hx⟩ := k.stop _ _ _ _ hr'
      cases hx
      refine ⟨N + 1, cg + 6, ?_, by omega⟩
      simp [run, hf, pieces, ev, evs, apply, bit, truthy, hw, hlast.mpr q, hg']
      omega
  · obtain ⟨s', c₂, m', hm, hr', N, cg, hg', h1, h2⟩ :=
      one_piece hg k (i + 4095) (by omega) 4095 i s h m v h' c (by omega) hi hr
    obtain ⟨N', c', hf', hc'⟩ := ih m' hm (i + 4095 + 1) s' h _ _ _ (by omega) (by omega) hr'
    have hg'' := run_le (Nat.le_max_left N N') _ _ _ _ hg'
    have hf'' := run_le (Nat.le_max_right N N') _ _ _ _ hf'
    have w1 : wrap (i + 4095) = i + 4095 := wrap_id (by omega) (by omega)
    have w2 : wrap (i + 4095 + 1) = i + 4095 + 1 := wrap_id (by omega) (by omega)
    have nl : ¬ band (n - i) (-4096) = 0 := fun z => q (hlast.mp z)
    refine ⟨max N N' + 1, cg + c' + 10, ?_, by omega⟩
    simp [run, hf, pieces, ev, evs, apply, bit, truthy, hw, nl, w1, w2, hg'', hf'']
    omega

end

/-- The arguments of a loop entered at any pass from `lo` to `n`. -/
def loopArgs (lo n : Int) (at_ : Int → Val → List Val) (as bs : List Val) : Prop :=
  ∃ i s, lo ≤ i ∧ i ≤ n ∧ as = [.int i, s] ∧ bs = at_ i s

theorem counted {R T : Prog} {f g w : Nat} {b : E} {lo n : Int} {at_ : Int → Val → List Val}
    (hf : R[f]? = some (pieces f g n)) (hg : R[g]? = some (piece g b)) (k : ∀ M, Counted M T w b lo n at_) :
    Jones R T { f, g := w, args := loopArgs lo n at_ } { once := 4, per := 8, every := 16384 } := by
  rintro M as bs h m v h₁ c ⟨i, s, hi, hn, rfl, rfl⟩ hr
  obtain ⟨N, c', hR, hc⟩ := all_pieces hf hg (k M) m i s h v h₁ c hi hn hr
  -- the loop of the program leaves the heap alone too
  have hh : h₁ = h := by
    clear hR hc
    induction m generalizing i s c with
    | zero => simp [run] at hr
    | succ m ih =>
      obtain ⟨s', cb, v', h₂, c₂, ct, hb, hc, hv, hct⟩ := (k M).pass _ i s h _ hi hn hr
      cases hv
      by_cases q : i = n
      · subst q
        cases m with
        | zero => simp [run] at hc
        | succ m => obtain ⟨cx, hx⟩ := (k M).stop _ _ _ _ hc; cases hx; rfl
      · exact ih (i := i + 1) (s := s') (c := c₂) (by omega) (by omega) hc
  exact ⟨N, v, h, c', hR, ⟨rfl, hh.symm⟩, by simp [Slack.over]; omega⟩

/-! ## The tactics: one for each rule, the same for every front end -/

section
open Lean Elab Tactic Meta

/-- What a run waits for: an operation, a test or a call with nothing left to run inside it. -/
def waiting (ty : Expr) (want : Expr → Bool) : Option Expr :=
  let waits (e : Expr) := e.isAppOfArity ``apply 3 || e.isAppOfArity ``truthy 1 || (e.getAppFn.isFVar && e.getAppNumArgs == 3)
  ty.find? fun e => !e.hasLooseBVars && waits e && want e && e.getAppArgs.all fun a => (a.find? waits).isNone

macro "run_simp" "at" h:ident : tactic => `(tactic| simp only [ev, evs, List.getElem?_cons_zero, List.getElem?_cons_succ,
  Option.bind_some, Option.bind_none, ite_true, ite_false, reduceIte, Bool.false_eq_true, reduceCtorEq, Nat.zero_add, Nat.add_zero] at $h:ident)

/-- Runs the program's side to its end, one goal for each way it can go. -/
syntax "run_program " ident : tactic
elab_rules : tactic | `(tactic| run_program $h) => do
  evalTactic (← `(tactic| try run_simp at $h))
  unless (← getUnsolvedGoals).isEmpty do withMainContext do
    let ty ← instantiateMVars (← getLocalDeclFromUserName h.getId).type
    if let some e := waiting ty fun _ => true then
      let t ← Term.exprToSyntax e
      if e.getAppFn.isFVar then evalTactic (← `(tactic| (rcases hq : $t with _ | ⟨_, _, _⟩ <;> simp only [hq] at $h:ident <;> run_program $h)))
      else evalTactic (← `(tactic| (cases hq : $t <;> simp only [hq] at $h:ident <;> run_program $h)))

/-- Runs the residual's side with what the program's run found out, answering its calls by the rows. -/
syntax "run_residual" : tactic
elab_rules : tactic | `(tactic| run_residual) => do
  let found ← withMainContext do
    (← getLCtx).foldlM (init := #[]) fun (found : Array Term) d => do
      if d.isImplementationDetail || !(← instantiateMVars d.type).isEq then return found else return found.push (← Term.exprToSyntax d.toExpr)
  evalTactic (← `(tactic| try simp only [ev, evs, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some,
    Option.bind_none, ite_true, ite_false, reduceIte, Bool.false_eq_true, reduceCtorEq, Nat.zero_add, Nat.add_zero, $[$found:term],*]))
  unless (← getUnsolvedGoals).isEmpty do withMainContext do
    if let some e := waiting (← instantiateMVars (← getMainTarget)) (·.getAppFn.isFVar) then
      let as ← Term.exprToSyntax (e.getArg! 1)
      for d in ← getLCtx do
        if d.isImplementationDetail || !d.type.isForall || (d.type.find? (· == e.appFn!.appFn!)).isNone then continue
        let row ← Term.exprToSyntax d.toExpr
        let saved ← saveState
        try
          withoutRecover do
            evalTactic (← `(tactic| obtain ⟨_, _, _, hr, hans, _⟩ := $row $as _ _ _ _ _ (by first | exact ⟨_, rfl, rfl⟩ | exact ⟨_, _, rfl, rfl⟩ | exact ⟨_, _, _, rfl, rfl⟩ | exact ⟨_, _, _, _, rfl, rfl⟩) (by assumption)))
            evalTactic (← `(tactic| first | (obtain ⟨ha, hb⟩ := hans; subst ha hb) | (obtain ⟨_, ha, hb⟩ := hans; cases ha; subst hb)))
            evalTactic (← `(tactic| run_residual))
          return
        catch _ => saved.restore
      throwError "no row answers {e}"
end

/-- Rule 1. Every body runs once, with calls that meet their rows. -/
macro "by_steps" rows:ident R:ident T:ident : tactic => `(tactic| (
  refine in_step $rows ?_ _ (by simp [$rows:ident])
  intro M CR CT ih
  simp only [Meets, $rows:ident, List.mem_cons, List.not_mem_nil, or_false, forall_eq_or_imp, forall_eq] at ih ⊢
  repeat (obtain ⟨_, ih⟩ : _ ∧ _ := ih)
  repeat' apply And.intro
  all_goals
    intro as bs h v h₁ c ha ht
    repeat (obtain ⟨_, ha⟩ : ∃ _, _ := ha)
    obtain ⟨ha, hb⟩ := ha
    subst ha hb
    simp only [$R:ident, $T:ident, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some] at ht ⊢
    run_program ht
    all_goals (cases ht; run_residual; refine ⟨_, _, _, rfl, ?_, by omega⟩; first | exact ⟨rfl, rfl⟩ | exact ⟨_, rfl, rfl⟩)))

/-- Rule 2. `body` is one pass of the residual's loop, `at_` how the program's loop is called at pass `i`. -/
macro "by_counting" T:ident body:ident at_:ident : tactic => `(tactic| (
  refine counted rfl rfl fun M => ⟨by decide, by decide, ?_, ?_⟩
  · intro CT i s h r hi hn ht
    simp only [$T:ident, $at_:ident, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some] at ht
    run_program ht
    all_goals first
      | (exfalso; have := @wrap_id; grind [apply, bit, truthy])
      | (cases ht
         iterate 6 apply Exists.intro
         refine ⟨fun CR e => ?_, ?_, rfl, ?_⟩
         · simp only [$body:ident]; run_residual; rfl
         · simp only [$at_:ident]
           refine Eq.trans ?_ (by assumption)
           have := @wrap_id
           grind [apply]
         · omega)
  · intro CT s h r ht
    simp only [$T:ident, $at_:ident, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some] at ht
    simp [ev, evs, apply, bit, truthy] at ht
    exact ⟨_, ht.symm⟩))

end Jones
