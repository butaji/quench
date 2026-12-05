//! The classes of ReadableStream, its reader and its controller, installed on the module table.

use super::*;

const STREAM_MEMBERS: [ClassMember<Member>; 7] = [
    ClassMember::Getter("locked", Member::Locked),
    ClassMember::Method("cancel", Member::Cancel, 0),
    ClassMember::Method("getReader", Member::GetReader, 0),
    ClassMember::Method("pipeThrough", Member::PipeThrough, 1),
    ClassMember::Method("pipeTo", Member::PipeTo, 1),
    ClassMember::Method("tee", Member::Tee, 0),
    ClassMember::Method("values", Member::Values, 0),
];

const READER_MEMBERS: [ClassMember<Member>; 4] = [
    ClassMember::Getter("closed", Member::ReaderClosed),
    ClassMember::Method("read", Member::ReaderRead, 0),
    ClassMember::Method("releaseLock", Member::ReaderReleaseLock, 0),
    ClassMember::Method("cancel", Member::ReaderCancel, 0),
];

const CONTROLLER_MEMBERS: [ClassMember<Member>; 4] = [
    ClassMember::Getter("desiredSize", Member::ControllerDesiredSize),
    ClassMember::Method("close", Member::ControllerClose, 0),
    ClassMember::Method("enqueue", Member::ControllerEnqueue, 0),
    ClassMember::Method("error", Member::ControllerError, 0),
];
