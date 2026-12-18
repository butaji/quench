//! The host operations of `util`, buffers, the console, readline, serialization, `structuredClone` and SQLite, by module.

/// Appends this part's families to the catalog and passes it to the next part.
macro_rules! util {
    ($next:ident $(, $rest:ident)*; $($done:tt)*) => { $next! { $($rest),*; $($done)*
    family crate::modules::util_callbackify_shared_vm {
        method "callbackify" (1) => callbackify,
        method "utilCallbackified" (2) => callbackified,
        method "utilCallbackifySettled" (1) => settled,
        method "utilCallbackifyInvoke" (0) => invoke,
    }
    family crate::modules::util_system_error_shared_vm {
        method "uvErrName" (0) => errname,
        method "uvGetErrorMap" (0) => error_map,
        method "uvGetErrorMessage" (0) => error_message,
        method "systemErrorField" (0) => system_error_field,
        method "systemErrorConstructor" (0) => system_error_constructor,
    }
    family crate::modules::util_shared_vm {
        method "parseEnv" (1) => parse_env,
        method "utilIsInsideNodeModules" (0) => is_inside_node_modules,
        method "utilProxyDetails" (0) => proxy_details,
        method "utilGetCallerLocation" (0) => get_caller_location,
        method "utilGetCallSites" (0) => get_call_sites,
        method "utilGuessHandleType" (1) => guess_handle_type,
        method "utilConstructorName" (0) => constructor_name,
        method "utilPreviewEntries" (0) => preview_entries,
        method "utilExternalValue" (0) => external_value,
        method "utilPromiseDetails" (0) => promise_details,
        method "utilMarkPromiseHandled" (0) => mark_promise_handled,
        method "utilOwnNonIndexProperties" (0) => own_non_index_properties,
    }
    family crate::modules::util_parse_args_shared_vm {
        method "parseArgs" (0) => parse,
        method "utilParseArgsPositional" (1) => positional_map,
    }
    family crate::modules::util_inspect_shared_vm {
        method "utilInspect" (2) => inspect,
        method "utilFormat" (0) => format,
        method "utilFormatWithOptions" (1) => format_with_options_operation,
        method "utilInspectStylize" (2) => stylize_operation,
    }
    family crate::modules::util_debuglog_shared_vm {
        method "utilDebuglog" (2) => debuglog,
        method "utilDebugLogger" (0) => debug_logger,
        method "utilDebugEnabled" (0) => debug_enabled_get,
        method "utilDebugWrite" (0) => debug_write,
        method "utilNoop" (0) => noop,
    }
    family crate::modules::util_mime_shared_vm {
        method "mimeTypeConstruct" (1) => construct_type,
        method "mimeTypeGet" (0) => get_field,
        method "mimeTypeSet" (1) => set_field,
        method "mimeTypeToString" (0) => type_to_string,
        method "mimeParamsConstruct" (0) => construct_params,
        method "mimeParamsDelete" (1) => params_delete,
        method "mimeParamsGet" (1) => params_get,
        method "mimeParamsHas" (1) => params_has,
        method "mimeParamsSet" (2) => params_set,
        method "mimeParamsEntries" (0) => params_entries,
        method "mimeParamsKeys" (0) => params_keys,
        method "mimeParamsValues" (0) => params_values,
        method "mimeParamsToString" (0) => params_to_string,
    }
    family crate::modules::util_comparisons_shared_vm {
        method "utilDiff" (2) => diff,
        method "utilIsDeepStrictEqual" (2) => is_deep_strict_equal,
    }
    family crate::modules::buffer_shared_vm {
        method "bufferGlobalGet" (0) => global_get,
        method "bufferGlobalSet" (1) => global_set,
        method "bufferConstructor" (0) => constructor,
    }
    family crate::modules::buffer_module {
        method "bufferClassConstructor" (3) => constructor,
        method "bufferFastConstructor" (3) => fast_constructor,
        method "bufferFrom" (3) => static_from,
        method "bufferOf" (0) => of,
        method "bufferAlloc" (3) => alloc,
        method "bufferAllocUnsafe" (1) => alloc_unsafe,
        method "bufferIsBuffer" (1) => is_buffer,
        method "bufferIsEncoding" (1) => is_encoding,
        method "bufferByteLength" (2) => byte_length,
        method "bufferStaticCompare" (2) => static_compare,
        method "bufferConcat" (2) => concat,
        method "bufferCopyBytesFrom" (3) => copy_bytes_from,
        method "bufferToString" (3) => to_string,
        method "bufferEquals" (1) => equals,
        method "bufferCompare" (5) => compare,
        method "bufferCopy" (4) => copy,
        method "bufferFill" (4) => fill,
        method "bufferWrite" (4) => write,
        method "bufferToJson" (0) => to_json,
        method "bufferSlice" (2) => slice,
        method "bufferInspect" (2) => inspect,
        method "bufferIndexOf" (3) => index_of,
        method "bufferSwap" (0) => swap,
        method "bufferEncodingSlice" (2) => encoding_slice,
        method "bufferEncodingWrite" (3) => encoding_write,
        method "bufferNumeric" (2) => numeric,
        method "bufferAliasGet" (0) => alias_get,
        method "bufferSlowBuffer" (1) => slow_buffer,
    }
    family crate::modules::blob_binding_shared_vm {
        method "blobBindingCreate" (0) => create,
        method "blobBindingStoreDataObject" (0) => store_data_object,
        method "blobBindingGetDataObject" (0) => get_data_object,
        method "blobBindingRevokeObjectUrl" (0) => revoke_object_url,
        method "blobBindingConcat" (0) => concat,
        method "blobBindingCreateFromFilePath" (0) => create_from_file_path,
        method "blobHandleGetReader" (0) => get_reader,
        method "blobHandleSlice" (0) => slice,
        method "blobReaderPull" (0) => pull,
        method "blobReaderSetWakeup" (0) => set_wakeup,
    }
    family crate::modules::buffer_binding_shared_vm {
        method "bufferBindingAtob" (0) => atob,
        method "bufferBindingBtoa" (0) => btoa,
        method "bufferBindingByteLengthUtf8" (0, leaf) => byte_length_utf8,
        method "bufferBindingCopy" (0) => copy,
        method "bufferBindingCompare" (0) => compare,
        method "bufferBindingCompareOffset" (0) => compare_offset,
        method "bufferBindingFill" (0) => fill,
        method "bufferBindingIndexOfBuffer" (0) => index_of_buffer,
        method "bufferBindingIndexOfNumber" (0) => index_of_number,
        method "bufferBindingIndexOfString" (0) => index_of_string,
        method "bufferBindingCopyArrayBuffer" (0) => copy_array_buffer,
        method "bufferBindingCreateUnsafeArrayBuffer" (0) => create_unsafe_array_buffer,
        method "bufferBindingArrayBufferAlignedOffset" (0) => array_buffer_aligned_offset,
        method "bufferBindingSwap16" (0) => swap16,
        method "bufferBindingSwap32" (0) => swap32,
        method "bufferBindingSwap64" (0) => swap64,
        method "bufferBindingMask" (0) => mask,
        method "bufferBindingStringLengthUtf8" (0) => string_length_utf8,
        method "bufferBindingAsciiSlice" (0, beside) => ascii_slice,
        method "bufferBindingBase64Slice" (0, beside) => base64_slice,
        method "bufferBindingBase64urlSlice" (0, beside) => base64url_slice,
        method "bufferBindingLatin1Slice" (0, beside) => latin1_slice,
        method "bufferBindingHexSlice" (0, beside) => hex_slice,
        method "bufferBindingUcs2Slice" (0, beside) => ucs2_slice,
        method "bufferBindingUtf8Slice" (0, beside) => utf8_slice,
        method "bufferBindingBase64Write" (0) => base64_write,
        method "bufferBindingBase64urlWrite" (0) => base64url_write,
        method "bufferBindingHexWrite" (0) => hex_write,
        method "bufferBindingUcs2Write" (0) => ucs2_write,
        method "bufferBindingAsciiWrite" (0) => ascii_write,
        method "bufferBindingLatin1Write" (0) => latin1_write,
        method "bufferBindingUtf8Write" (0, beside) => utf8_write,
        method "bufferBindingSetDetachKey" (0) => set_detach_key,
    }
    family crate::modules::buffer_predicates {
        method "bufferBindingIsUtf8" (1) => is_utf8,
        method "bufferBindingIsAscii" (1) => is_ascii,
        method "bufferBindingIsLatin1" (1) => is_latin1,
    }
    family crate::modules::clone_shared_vm {
        method "markAsUncloneable" (1, beside) => mark_as_uncloneable,
        method "messagingStructuredClone" (2) => structured_clone,
        method "markAsUntransferable" (1) => mark_as_untransferable,
        method "isMarkedAsUntransferable" (1) => is_marked_as_untransferable,
        global "structuredClone" (1) => structured_clone,
    }
    family crate::modules::blob_shared_vm {
        method "webApisInitialize" (0) => initialize_globals,
        method "blobMembers" (0) => member,
    }
    family crate::modules::node_errors_shared_vm {
        method "nodeErrorConstructor" (0) => constructor,
        method "errorSourcePositions" (0) => source_positions,
        method "errorSetSourceMapsEnabled" (1) => set_source_maps_enabled,
        method "errorTriggerUncaughtException" (2) => trigger_uncaught_exception,
        method "nodeErrorToString" (0) => to_string,
        method "nodeErrorBrand" (0) => brand,
    }
    family crate::modules::console_shared_vm {
        method "consoleWrite" (0) => write [row plain_text(1, "consoleWritePlain")],
        method "scalarConsoleLog" (0) => write_scalar_number,
        method "consoleWritePlain" (0) => write_plain,
        method "consoleLoad" (0) => load,
        method "consoleWriterInitialize" (0) => initialize_writer,
    }
    family crate::modules::console_class_shared_vm {
        method "consoleMethod" (0) => invoke,
        method "consoleConstructor" (1) => constructor,
        method "consoleNoop" (0) => noop,
        method "consoleContext" (1) => context,
        method "consoleCreateTask" (0) => create_task,
        method "consoleTaskRun" (1) => task_run,
    }
    family crate::modules::util_style_shared_vm {
        method "styleText" (2) => style_text,
    }
    family crate::modules::readline_shared_vm {
        method "readlineSetRawMode" (1) => set_raw_mode,
        method "readlineQuestionInternal" (2) => question_internal,
        method "readlineOnLine" (1) => on_line,
        method "readlineQuestionCancel" (0) => question_cancel,
        method "readlineWriteToOutput" (1) => write_to_output,
        method "readlineAddHistory" (0) => add_history,
        method "readlineRefreshLine" (0) => refresh_line,
        method "readlineNormalWrite" (1) => normal_write,
        method "readlineInsertString" (1) => insert_string,
        method "readlineDeleteLeft" (0) => delete_left,
        method "readlineDeleteRight" (0) => delete_right,
        method "readlineDeleteLineLeft" (0) => delete_line_left,
        method "readlineDeleteLineRight" (0) => delete_line_right,
        method "readlineLine" (0) => line,
        method "readlineHistoryNext" (0) => history_next,
        method "readlineHistoryPrev" (0) => history_prev,
        method "readlineGetDisplayPos" (1) => get_display_pos,
        method "readlineMoveCursor" (1) => move_cursor_by,
        method "readlineTtyWrite" (2) => tty_write,
        method "readlineKeypressData" (1) => keypress_data,
        method "readlineKeypressNewListener" (1) => keypress_new_listener,
        method "readlineInputError" (1) => input_error,
        method "readlineInputKeypress" (2) => input_keypress,
        method "readlineInputTermEnd" (0) => input_term_end,
        method "readlineOutputResize" (0) => output_resize,
        method "readlineDetach" (0) => detach,
        method "readlineInputData" (1) => input_data,
        method "readlineInputEnd" (0) => input_end,
        method "readlineAborted" (0) => aborted,
        method "readlineUnlistenAbort" (0) => unlisten_abort,
        method "readlineInterfaceConstructor" (4) => interface_constructor,
        method "readlineLegacyConstructor" (4) => legacy_constructor,
        method "readlineCompleterAdapter" (2) => completer_adapter,
        method "readlinePromisesConstructor" (4) => promises_constructor,
        method "readlineColumns" (0) => columns,
        method "readlineSetPrompt" (1) => set_prompt,
        method "readlineGetPrompt" (0) => get_prompt,
        method "readlinePrompt" (1) => prompt,
        method "readlineClose" (0) => close,
        method "readlinePause" (0) => pause,
        method "readlineResume" (0) => resume,
        method "readlineWrite" (2) => write,
        method "readlineClearCurrentLine" (0) => clear_current_line,
        method "readlineGetCursorPos" (0) => get_cursor_pos,
        method "readlineAsyncIterator" (0) => async_iterator,
        method "readlineDispose" (0) => dispose,
        method "readlineIteratorLine" (1) => iterator_line,
        method "readlineIteratorError" (1) => iterator_error,
        method "readlineIteratorClose" (0) => iterator_close,
        method "readlineIteratorNext" (0) => iterator_next,
        method "readlineIteratorReturn" (0) => iterator_return,
        method "readlineIteratorThrow" (1) => iterator_throw,
        method "readlineIteratorSelf" (0) => iterator_self,
        method "readlineQuestion" (3) => question,
        method "readlineQuestionPromise" (1) => question_promise,
        method "readlineQuestionAbort" (0) => question_abort,
        method "readlineQuestionAnswered" (1) => question_answered,
        method "readlineQuestionResolve" (1) => question_resolve,
        method "readlineQuestionReject" (1) => question_reject,
        method "readlineQuestionAbortReject" (0) => question_abort_reject,
        method "readlineAliasGet" (0) => alias_get,
        method "readlineFieldGet" (0) => field_get,
        method "readlineFieldSet" (1) => field_set,
        method "readlineCreateInterface" (4) => create_interface,
        method "readlineClearLine" (3) => clear_line,
        method "readlineClearScreenDown" (2) => clear_screen_down,
        method "readlineCursorTo" (4) => cursor_to,
        method "readlineEmitKeypressEvents" (1) => emit_keypress_events,
        method "readlineMoveCursorCommand" (4) => move_cursor,
        method "readlineReadline" (1) => readline_constructor,
        method "readlineReadlineCursorTo" (1) => readline_cursor_to,
        method "readlineReadlineMoveCursor" (2) => readline_move_cursor,
        method "readlineReadlineClearLine" (1) => readline_clear_line,
        method "readlineReadlineClearScreenDown" (0) => readline_clear_screen_down,
        method "readlineReadlineCommit" (0) => readline_commit,
        method "readlineReadlineRollback" (0) => readline_rollback,
    }
    family crate::modules::webidl_shared_vm {
        method "byteStringEnd" (1, beside) => byte_string_end,
        method "headerFields" (2, beside) => header_fields,
    }
    family crate::modules::util_lazy_shared_vm {
        method "utilDefineLazyProperties" (0) => define_lazy_properties,
        method "utilLazyPropertyInitialize" (0) => initialize_lazy_export,
    }
    family crate::modules::serdes_shared_vm {
        method "serdesSerializer" (0) => serializer,
        method "serdesDeserializer" (1) => deserializer,
        method "serdesPrune" (0) => prune_collected,
        method "serdesWriteHeader" (0) => write_header,
        method "serdesWriteValue" (1) => write_value,
        method "serdesReleaseBuffer" (0) => release_buffer,
        method "serdesTransferArrayBuffer" (2) => transfer_array_buffer,
        method "serdesWriteUint32" (1) => write_uint32,
        method "serdesWriteUint64" (2) => write_uint64,
        method "serdesWriteDouble" (1) => write_double,
        method "serdesWriteRawBytes" (1) => write_raw_bytes,
        method "serdesTreatViewsAsHostObjects" (1) => treat_views_as_host_objects,
        method "serdesReadHeader" (0) => read_header,
        method "serdesReadValue" (0) => read_value,
        method "serdesReceiveArrayBuffer" (2) => receive_array_buffer,
        method "serdesWireFormatVersion" (0) => wire_format_version,
        method "serdesReadUint32" (0) => read_uint32,
        method "serdesReadUint64" (0) => read_uint64,
        method "serdesReadDouble" (0) => read_double,
        method "serdesReadRawBytes" (1) => read_raw_bytes,
    }
    family crate::modules::icu_binding_shared_vm {
        #[cfg(quench_icu)]
        method "icuGetConverter" (2) => get_converter,
        #[cfg(quench_icu)]
        method "icuDecode" (4) => decode,
        #[cfg(quench_icu)]
        method "icuStringWidth" (3) => string_width,
        #[cfg(quench_icu)]
        method "icuTranscode" (3) => transcode,
        #[cfg(quench_icu)]
        method "icuErrorName" (1) => error_name,
    }
    family crate::modules::sqlite_shared_vm {
        method "sqliteDatabase" (2) => database::member,
        method "sqliteStatement" (2) => statement::member,
    }
    } };
}
pub(super) use util;
