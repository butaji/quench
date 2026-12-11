//! Remaps standalone `ProgramBuilder` atom IDs into the hosting VM's shared atom table.

use super::constant_fields::FieldConstant;
use super::{
    Atom, Function, FunctionHeader, Instr, PackedHeader, ReceiverPath, ResidualProgram,
    WideInstruction,
};

impl ResidualProgram {
    /// Rewrites every atom index stored across site tables, functions, and instructions using `map`.
    pub(crate) fn remap_atoms(&mut self, map: &[Atom]) {
        self.remap_site_tables(map);
        for index in 0..self.functions.len() {
            let slot = self.functions.entry_mut(index);
            if let Some(record) = slot.record.get_mut() {
                let func = std::rc::Rc::make_mut(record);
                remap_function_atoms(func, map);
                slot.header = PackedHeader::pack(&FunctionHeader::of(func));
            }
        }
    }

    fn remap_site_tables(&mut self, map: &[Atom]) {
        for index in 0..self.method_sites.len() {
            let site = self.method_sites.entry_mut(index);
            site.atom = map[site.atom as usize];
            if let Some((atom, cache)) = site.receiver_path.get() {
                site.receiver_path = ReceiverPath::at(map[atom as usize], cache);
            }
        }
        for index in 0..self.object_sites.len() {
            remap_atom_slice(&mut self.object_sites.entry_mut(index).atoms, map);
        }
        for index in 0..self.field_sites.len() {
            let site = self.field_sites.entry_mut(index);
            site.first.0 = map[site.first.0 as usize];
            if let Some((atom, _)) = &mut site.second {
                *atom = map[*atom as usize];
            }
            if let Some((atom, _)) = &mut site.sink {
                *atom = map[*atom as usize];
            }
        }
    }
}

fn remap_atom_slice(atoms: &mut [Atom], map: &[Atom]) {
    for atom in atoms {
        *atom = map[*atom as usize];
    }
}

fn remap_option_atom(slot: &mut Option<Atom>, map: &[Atom]) {
    if let Some(atom) = slot {
        *atom = map[*atom as usize];
    }
}

fn remap_function_atoms(func: &mut Function, map: &[Atom]) {
    remap_option_atom(&mut func.name, map);
    remap_option_atom(&mut func.inferred_name, map);
    remap_option_atom(&mut func.super_home_atom, map);
    remap_atom_slice(&mut func.parameter_atoms, map);
    remap_atom_slice(&mut func.local_atoms, map);
    remap_atom_slice(&mut func.environment_atoms, map);
    remap_atom_slice(&mut func.lexical_atoms, map);
    for field in func.constant_fields.iter_mut() {
        field.atom = map[field.atom as usize];
        if let FieldConstant::String(atom) = &mut field.value {
            *atom = map[*atom as usize];
        }
    }
    remap_function_code(&mut func.code, &mut func.wide, map);
}

fn remap_function_code(code: &mut [Instr], wide: &mut Vec<WideInstruction>, map: &[Atom]) {
    for slot in code.iter_mut() {
        if slot.is_wide() {
            let wid = slot.wide_index();
            let ins = wide[wid];
            if ins.op().immediate_names_atom(ins.b()) {
                wide[wid] = WideInstruction::new(
                    ins.op(),
                    ins.a(),
                    ins.b(),
                    ins.c(),
                    map[ins.imm() as usize],
                );
            }
            continue;
        }
        let ins = slot.as_wide();
        if ins.op().immediate_names_atom(ins.b()) {
            let new_imm = map[ins.imm() as usize];
            if let Some(packed) = Instr::try_new(ins.op(), ins.a(), ins.b(), ins.c(), new_imm) {
                *slot = packed;
            } else {
                let wid = wide.len();
                wide.push(WideInstruction::new(ins.op(), ins.a(), ins.b(), ins.c(), new_imm));
                *slot = Instr::wide(wid).expect("wide index fits");
            }
        }
    }
}
