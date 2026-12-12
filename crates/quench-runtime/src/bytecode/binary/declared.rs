//! The declared environment's encoding: its declarations, members, parameters, docs, layouts and
//! type names, written after the program's module tables and read back in the same order.

use super::*;

/// The declared environment: none (0), or its declarations, enum constants, class fields, signatures,
/// locals, parameter members, parameter classes, parameter language sets and receiver layouts (1).
pub(super) fn write_declared_types(
    out: &mut BinaryWriter,
    declared: Option<&crate::bytecode::DeclaredTypes>,
) {
    let Some(declared) = declared else {
        out.u8(0);
        return;
    };
    out.u8(1);
    write_declared_entries(out, declared);
    write_declared_members(out, declared);
    write_declared_parameters(out, declared);
    write_declared_docs(out, &declared.docs);
    write_declared_layouts(out, declared);
    write_type_names(out, declared.type_names.as_deref());
}

/// The declarations and enum constants of a declared environment.
fn write_declared_entries(out: &mut BinaryWriter, declared: &crate::bytecode::DeclaredTypes) {
    out.u32(declared.declared.len() as u32);
    for entry in &declared.declared {
        out.u8(entry.kind.binary_tag());
        out.string(entry.name.as_deref().unwrap_or(""));
        out.bool(entry.name.is_some());
        out.u32(entry.start);
        out.u32(entry.end);
    }
    out.u32(declared.enum_constants.len() as u32);
    for (enumeration, member, value) in &declared.enum_constants {
        out.string(enumeration);
        out.string(member);
        match value {
            crate::bytecode::EnumConstant::Number(number) => {
                out.u8(0);
                out.u64(number.to_bits());
            }
            crate::bytecode::EnumConstant::String(text) => {
                out.u8(1);
                out.string(text);
            }
        }
    }
}

/// The class fields, signatures, locals and parameter members of a declared environment.
fn write_declared_members(out: &mut BinaryWriter, declared: &crate::bytecode::DeclaredTypes) {
    out.u32(declared.fields.len() as u32);
    for field in &declared.fields {
        out.u32(field.class_start);
        out.string(&field.name);
        out.u16(field.languages);
        out.u16(field.elements);
        out.u8(u8::from(field.is_static));
    }
    out.u32(declared.signatures.len() as u32);
    for signature in &declared.signatures {
        out.u32(signature.start);
        out.u16(signature.returns);
        out.u16(signature.rest);
        out.u16(signature.this);
    }
    out.u32(declared.locals.len() as u32);
    for local in &declared.locals {
        out.u32(local.function);
        out.string(&local.name);
        out.u16(local.languages);
        out.u16(local.elements);
    }
    out.u32(declared.members.len() as u32);
    for member in &declared.members {
        out.u32(member.function);
        out.u16(member.parameter);
        out.string(&member.name);
        out.u16(member.languages);
    }
}

/// The parameter classes and parameter language sets of a declared environment.
fn write_declared_parameters(out: &mut BinaryWriter, declared: &crate::bytecode::DeclaredTypes) {
    out.u32(declared.parameter_classes.len() as u32);
    for parameter in &declared.parameter_classes {
        out.u32(parameter.function);
        out.u16(parameter.parameter);
        out.u32(parameter.class);
    }
    out.u32(declared.parameters.len() as u32);
    for parameter in &declared.parameters {
        out.u32(parameter.function);
        out.u16(parameter.parameter);
        out.u16(parameter.languages);
    }
}

/// The receiver layouts and local members of a declared environment.
fn write_declared_layouts(out: &mut BinaryWriter, declared: &crate::bytecode::DeclaredTypes) {
    out.u32(declared.layouts.len() as u32);
    for layout in &declared.layouts {
        out.u32(layout.class_start);
        out.u32(layout.names.len() as u32);
        for name in &layout.names {
            out.string(name);
        }
    }
    out.u32(declared.local_members.len() as u32);
    for member in &declared.local_members {
        out.u32(member.function);
        out.string(&member.local);
        out.string(&member.member);
        out.u16(member.languages);
    }
}

/// The declared type names, or none (0) when the environment has none (1 otherwise).
fn write_type_names(
    out: &mut BinaryWriter,
    type_names: Option<&[crate::bytecode::declared_types::SavedTypeName]>,
) {
    match type_names {
        None => out.u8(0),
        Some(names) => {
            out.u8(1);
            out.u32(names.len() as u32);
            for name in names.iter() {
                out.string(&name.name);
                out.u16(name.languages);
                out.bool(name.alias);
                out.bool(name.class.is_some());
                out.u32(name.class.unwrap_or(0));
                out.bool(name.members.is_some());
                if let Some(members) = &name.members {
                    out.u32(members.len() as u32);
                    for (member, languages) in members.iter() {
                        out.string(member);
                        out.u16(*languages);
                    }
                }
            }
        }
    }
}

pub(super) fn read_declared_types(
    input: &mut BinaryReader<'_>,
) -> Result<Option<Box<crate::bytecode::DeclaredTypes>>, String> {
    if input.u8()? == 0 {
        return Ok(None);
    }
    let mut declared = crate::bytecode::DeclaredTypes::default();
    read_declared_entries(input, &mut declared)?;
    read_declared_members(input, &mut declared)?;
    read_declared_parameters(input, &mut declared)?;
    declared.docs = read_declared_docs(input)?;
    read_declared_layouts(input, &mut declared)?;
    declared.type_names = read_type_names(input)?;
    Ok(Some(Box::new(declared)))
}

/// The declarations and enum constants of a declared environment (`write_declared_entries`).
fn read_declared_entries(
    input: &mut BinaryReader<'_>,
    declared: &mut crate::bytecode::DeclaredTypes,
) -> Result<(), String> {
    declared.declared = input.list(|input| {
        let kind = crate::bytecode::DeclaredKind::from_binary_tag(input.u8()?)
            .ok_or_else(|| "invalid declared kind".to_string())?;
        let name = input.string()?;
        let named = input.bool()?;
        Ok(crate::bytecode::Declared {
            kind,
            name: named.then(|| name.into_boxed_str()),
            start: input.u32()?,
            end: input.u32()?,
        })
    })?;
    declared.enum_constants = input.list(|input| {
        let enumeration = input.string()?.into_boxed_str();
        let member = input.string()?.into_boxed_str();
        let value = match input.u8()? {
            0 => crate::bytecode::EnumConstant::Number(f64::from_bits(input.u64()?)),
            1 => crate::bytecode::EnumConstant::String(input.string()?.into_boxed_str()),
            _ => return Err("invalid enum constant tag".to_string()),
        };
        Ok((enumeration, member, value))
    })?;
    Ok(())
}
/// The class fields, signatures, locals and parameter members (`write_declared_members`).
fn read_declared_members(
    input: &mut BinaryReader<'_>,
    declared: &mut crate::bytecode::DeclaredTypes,
) -> Result<(), String> {
    declared.fields = input.list(read_declared_field)?;
    declared.signatures = input.list(read_declared_signature)?;
    declared.locals = input.list(read_declared_local)?;
    declared.members = input.list(read_declared_member)?;
    Ok(())
}

/// One class field, as `write_declared_members` wrote it.
fn read_declared_field(
    input: &mut BinaryReader<'_>,
) -> Result<crate::bytecode::declared_types::DeclaredField, String> {
    let class_start = input.u32()?;
    let name = input.string()?.into_boxed_str();
    let languages = input.u16()?;
    let elements = input.u16()?;
    let is_static = match input.u8()? {
        0 => false,
        1 => true,
        _ => return Err("invalid declared field static flag".to_string()),
    };
    Ok(crate::bytecode::declared_types::DeclaredField {
        class_start,
        name,
        languages,
        elements,
        is_static,
    })
}

/// One signature's positions and language sets, as `write_declared_members` wrote them.
fn read_declared_signature(
    input: &mut BinaryReader<'_>,
) -> Result<crate::bytecode::DeclaredSignature, String> {
    Ok(crate::bytecode::DeclaredSignature {
        start: input.u32()?,
        returns: input.u16()?,
        rest: input.u16()?,
        this: input.u16()?,
    })
}

/// One declared local, as `write_declared_members` wrote it.
fn read_declared_local(
    input: &mut BinaryReader<'_>,
) -> Result<crate::bytecode::DeclaredLocal, String> {
    Ok(crate::bytecode::DeclaredLocal {
        function: input.u32()?,
        name: input.string()?.into_boxed_str(),
        languages: input.u16()?,
        elements: input.u16()?,
    })
}

/// One property a parameter's type literal declares, as `write_declared_members` wrote it.
fn read_declared_member(
    input: &mut BinaryReader<'_>,
) -> Result<crate::bytecode::DeclaredMember, String> {
    Ok(crate::bytecode::DeclaredMember {
        function: input.u32()?,
        parameter: input.u16()?,
        name: input.string()?.into_boxed_str(),
        languages: input.u16()?,
    })
}

/// The parameter classes and parameter language sets (`write_declared_parameters`).
fn read_declared_parameters(
    input: &mut BinaryReader<'_>,
    declared: &mut crate::bytecode::DeclaredTypes,
) -> Result<(), String> {
    declared.parameter_classes = input.list(|input| {
        Ok(crate::bytecode::DeclaredParameterClass {
            function: input.u32()?,
            parameter: input.u16()?,
            class: input.u32()?,
        })
    })?;
    declared.parameters = input.list(|input| {
        Ok(crate::bytecode::DeclaredParameter {
            function: input.u32()?,
            parameter: input.u16()?,
            languages: input.u16()?,
        })
    })?;
    Ok(())
}

/// The receiver layouts and local members (`write_declared_layouts`).
fn read_declared_layouts(
    input: &mut BinaryReader<'_>,
    declared: &mut crate::bytecode::DeclaredTypes,
) -> Result<(), String> {
    declared.layouts = input.list(|input| {
        let class_start = input.u32()?;
        let names = input.list(|input| Ok(input.string()?.into_boxed_str()))?;
        Ok(crate::bytecode::declared_types::DeclaredLayout {
            class_start,
            names: names.into_boxed_slice(),
        })
    })?;
    declared.local_members = input.list(|input| {
        Ok(crate::bytecode::DeclaredLocalMember {
            function: input.u32()?,
            local: input.string()?.into_boxed_str(),
            member: input.string()?.into_boxed_str(),
            languages: input.u16()?,
        })
    })?;
    Ok(())
}

/// The declared type names, if the environment has any (`write_type_names`).
fn read_type_names(
    input: &mut BinaryReader<'_>,
) -> Result<Option<std::rc::Rc<[crate::bytecode::SavedTypeName]>>, String> {
    match input.u8()? {
        0 => Ok(None),
        1 => {
            let names = input.list(|input| {
                let name = input.string()?.into_boxed_str();
                let languages = input.u16()?;
                let alias = input.bool()?;
                let has_class = input.bool()?;
                let class = input.u32()?;
                let members = if input.bool()? {
                    Some(
                        input
                            .list(|input| Ok((input.string()?.into_boxed_str(), input.u16()?)))?
                            .into_boxed_slice(),
                    )
                } else {
                    None
                };
                Ok(crate::bytecode::SavedTypeName {
                    name,
                    languages,
                    alias,
                    class: has_class.then_some(class),
                    members,
                })
            })?;
            Ok(Some(names.into()))
        }
        _ => Err("invalid saved type names tag".to_string()),
    }
}

/// The JSDoc comments that type functions from outside their text (`DeclaredDoc`).
fn write_declared_docs(
    out: &mut BinaryWriter,
    docs: &[crate::bytecode::declared_types::DeclaredDoc],
) {
    out.u32(docs.len() as u32);
    for doc in docs {
        out.u32(doc.function);
        out.u32(doc.start);
        out.u32(doc.end);
    }
}

fn read_declared_docs(
    input: &mut BinaryReader<'_>,
) -> Result<Vec<crate::bytecode::declared_types::DeclaredDoc>, String> {
    input.list(|input| {
        Ok(crate::bytecode::declared_types::DeclaredDoc {
            function: input.u32()?,
            start: input.u32()?,
            end: input.u32()?,
        })
    })
}
