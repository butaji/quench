//! Module records: a module's requests, link plan and the static analysis a compile cache keeps
//! for its text, and the encodings of their optional strings.

use super::*;

#[inline]
pub(super) fn write_optional_string(out: &mut BinaryWriter, value: Option<&str>) {
    match value {
        Some(value) => {
            out.u8(OPTIONAL_STRING_SOME);
            out.string(value);
        }
        None => out.u8(OPTIONAL_STRING_NONE),
    }
}

fn read_optional_string(input: &mut BinaryReader<'_>) -> Result<Option<String>, String> {
    match input.u8()? {
        OPTIONAL_STRING_NONE => Ok(None),
        OPTIONAL_STRING_SOME => input.string().map(Some),
        _ => Err("invalid optional residual string".into()),
    }
}

pub(super) fn write_module_requests(out: &mut BinaryWriter, requests: &[ModuleRequest]) {
    out.u32(requests.len() as u32);
    for request in requests {
        write_request_header(
            out,
            &request.source,
            request.phase,
            request.module_type.as_deref(),
        );
    }
}

/// A module request's header: its source, phase and module type, as a request and an import
/// binding both begin (`read_module_request` reads it back).
pub(super) fn write_request_header(
    out: &mut BinaryWriter,
    source: &str,
    phase: ModuleRequestPhase,
    module_type: Option<&str>,
) {
    out.string(source);
    out.u8(phase.binary_tag());
    write_optional_string(out, module_type);
}

pub(super) fn read_module_request(input: &mut BinaryReader<'_>) -> Result<ModuleRequest, String> {
    let source = input.string()?;
    let phase = ModuleRequestPhase::from_binary_tag(input.u8()?)
        .ok_or_else(|| "invalid residual module request phase".to_string())?;
    let module_type = read_optional_string(input)?;
    Ok(ModuleRequest {
        source,
        phase,
        module_type,
    })
}

#[inline]
pub(super) fn read_module_requests(
    input: &mut BinaryReader<'_>,
) -> Result<Vec<ModuleRequest>, String> {
    input.list(read_module_request)
}

pub(super) fn write_module_link_plan(out: &mut BinaryWriter, plan: Option<&ModuleLinkPlan>) {
    let Some(plan) = plan else {
        out.u8(MODULE_LINK_PLAN_NONE);
        return;
    };
    out.u8(MODULE_LINK_PLAN_SOME);
    out.u32(plan.locals.len() as u32);
    for (local, exported) in &plan.locals {
        out.string(local);
        out.string(exported);
    }
    out.u32(plan.hoisted_functions.len() as u32);
    for (binding, function) in &plan.hoisted_functions {
        out.string(binding);
        out.string(function);
    }
    out.u32(plan.reexports.len() as u32);
    for reexport in &plan.reexports {
        out.u8(reexport.kind().binary_tag());
        match reexport {
            ModuleReexport::Named {
                source,
                imported,
                exported,
            } => {
                out.string(source);
                out.string(imported);
                out.string(exported);
            }
            ModuleReexport::Star { source } => out.string(source),
            ModuleReexport::Namespace { source, exported } => {
                out.string(source);
                out.string(exported);
            }
        }
    }
}

pub(super) fn read_module_link_plan(
    input: &mut BinaryReader<'_>,
) -> Result<Option<ModuleLinkPlan>, String> {
    Ok(match input.u8()? {
        MODULE_LINK_PLAN_NONE => None,
        MODULE_LINK_PLAN_SOME => Some(ModuleLinkPlan {
            locals: input.list(|input| Ok((input.string()?, input.string()?)))?,
            hoisted_functions: input.list(|input| Ok((input.string()?, input.string()?)))?,
            reexports: input.list(|input| {
                let kind = ModuleReexportKind::from_binary_tag(input.u8()?)
                    .ok_or_else(|| "invalid residual module re-export kind".to_string())?;
                Ok(match kind {
                    ModuleReexportKind::Named => ModuleReexport::Named {
                        source: input.string()?,
                        imported: input.string()?,
                        exported: input.string()?,
                    },
                    ModuleReexportKind::Star => ModuleReexport::Star {
                        source: input.string()?,
                    },
                    ModuleReexportKind::Namespace => ModuleReexport::Namespace {
                        source: input.string()?,
                        exported: input.string()?,
                    },
                })
            })?,
        }),
        _ => return Err("invalid residual module link plan tag".into()),
    })
}
