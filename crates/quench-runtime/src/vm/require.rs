//! Object and callable requirements of builtins, and the TypeError each failed one reports.

use super::*;

/// A shape a value must have. Each variant names the TypeError message reported when the
/// value lacks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::vm) enum Expected {
    AgentStartExpectsAString,
    AgentReceiveBroadcastExpectsACallback,
    AgentSetTimeoutExpectsACallback,
    CannotDeleteArrayLikeProperty,
    ArrayLengthIsNotWritable,
    CannotSetArrayLength,
    CannotSetArrayLikeLength,
    ArrayLikeLengthExceedsSafeInteger,
    ArrayConcatIndexExceedsSafeInteger,
    ArrayConcatLengthExceedsSafeInteger,
    ArraySpeciesIsNotAConstructor,
    SpliceResultExceedsSafeInteger,
    CannotDeleteArrayLikeElement,
    RevokedProxy,
    FlatMapCallbackIsNotCallable,
    FlattenedArrayIndexExceedsSafeInteger,
    ArrayCallbackReceiverIsNullish,
    TypedArrayCallbackReceiverIsInvalid,
    ArrayCallbackIsNotCallable,
    ReduceOfEmptyArrayWithNoInitialValue,
    TypedArrayLastIndexOfReceiverIsInvalid,
    ToLocaleStringIsNotCallable,
    CannotCreateDataProperty,
    SortComparatorIsNotCallable,
    TypedArrayOfReceiverIsNotAConstructor,
    TypedArrayConstructorReturnedInvalidResult,
    TypedArrayFromReceiverIsNotAConstructor,
    ArrayFromMapFunctionIsNotCallable,
    IteratorMethodIsNotCallable,
    IteratorMethodDidNotReturnAnObject,
    ArrayFromAsyncMapperIsNotCallable,
    IteratorResultIsNotAnObject,
    CannotSetResultLength,
    AtomicsWaitNotifyRequiresIntArrayOrBigIntArray,
    SharedBackingDisappeared,
    AtomicsWaitCannotBlockInThisAgent,
    SharedWaitFailed,
    SharedNotifyFailed,
    SharedAtomicAccessFailed,
    UnsupportedSharedAtomicOperation,
    SharedAsyncWaitFailed,
    CannotCreateAsyncWaitResult,
    AtomicsRequiresAnIntegerTypedArray,
    AtomicsRequiresAnAttachedIntegerTypedArray,
    AtomicsOperationRequiresAWritableBuffer,
    AtomicsBigIntElementIsInvalid,
    InvalidAtomicBigInt,
    AtomicsWaitRequiresSharedIntArrayOrBigIntArray,
    AtomicsWaitCannotBlockIndefinitely,
    AtomicsNotifyRequiresIntArrayOrBigIntArray,
    BigIntPrototypeValueOfCalledOnIncompatibleReceiver,
    InvalidBigIntReceiver,
    BigIntAsNRequiresBits,
    FunctionBelongsToAnUnavailableProgram,
    ClassConstructorCannotBeCalledWithoutNew,
    ConstructorIsNotAUserFunction,
    AssignmentToFunctionNameBinding,
    AssignmentToConstantVariable,
    CannotAssignToReadOnlyGlobalBinding,
    ClassExtendsValueIsNotAConstructorOrNull,
    CannotConvertASymbolValueToANumber,
    CannotConvertASymbolValueToAString,
    SymbolToPrimitiveIsNotCallable,
    CannotConvertObjectToPrimitiveValue,
    NewTargetIsNotAConstructor,
    FunctionIndexIsOutsideItsProgram,
    InvalidBoundFunction,
    DerivedConstructorMayOnlyReturnAnObjectOrUndefined,
    SuperclassIsNotAConstructor,
    AbstractModuleSourceCannotBeConstructed,
    IteratorConstructorCannotBeCalledOrConstructed,
    ProxyTargetMustBeAnObject,
    ProxyHandlerMustBeAnObject,
    TypedArrayIsAnAbstractConstructor,
    BigIntCannotBeCalledWithNew,
    SymbolIsNotAConstructor,
    CannotUseADetachedArrayBuffer,
    ForStepIsZero,
    DataViewMethodCalledOnIncompatibleReceiver,
    DataViewAccessorCalledOnIncompatibleReceiver,
    DetachedDataView,
    CannotWriteToAnImmutableArrayBuffer,
    DataViewIsOutOfBounds,
    DataViewBufferIsInvalid,
    CannotConvertUndefinedOrNullToObject,
    DatePrototypeSymbolToPrimitiveRequiresAnObject,
    InvalidHint,
    DateMethodCalledOnIncompatibleReceiver,
    DisposableStackReceiverIsInvalid,
    AsyncDisposableStackReceiverIsInvalid,
    AsyncIteratorReturnIsNotCallable,
    UsingValueIsNotAnObject,
    DisposeMethodIsNotCallable,
    AwaitUsingValueIsNotAnObject,
    AsyncDisposeMethodIsNotCallable,
    DisposableStackAdoptCallbackIsNotCallable,
    DisposableStackDeferCallbackIsNotCallable,
    AssignmentToImmutableBinding,
    CannotWriteTypedArrayIndex,
    ErrorPrototypeToStringCalledOnNullishValue,
    ErrorPrototypeToStringCalledOnNonObjectValue,
    DynamicProgramStoreIsFull,
    #[cfg(not(feature = "lane"))]
    DynamicSourceCompilationRequiresTheInterpreter,
    DynamicProgramIsUnavailable,
    DynamicFunctionBodyIsUnavailable,
    HostStackFormatterRootExpired,
    InvalidArgument,
    ErrorCaptureStackTraceTargetMustBeAnObject,
    NativeGuestCodeRequiredSourceCompilationIsUnavailable,
    AttemptToPerformArithmeticOnANonNumber,
    NumberHasNoIntegerRepresentation,
    AttemptToConcatenateANonStringValue,
    FinalizationRegistryCallbackIsNotCallable,
    InvalidFinalizationNative,
    FinalizationRegistryTargetAndHeldValueMustDiffer,
    InvalidFinalizationRegistryReceiver,
    DelegatedIteratorMethodIsNotCallable,
    IteratorReturnMethodIsNotCallable,
    DelegatedIteratorHasNoThrowMethod,
    GeneratorIsAlreadyExecuting,
    IteratorReturnResultIsNotAnObject,
    IteratorThrowMethodIsNotCallable,
    IteratorThrowResultIsNotAnObject,
    GroupByCallbackIsNotCallable,
    GroupByIterationExceedsTheSafeIntegerLimit,
    CannotDefineArrayLiteralElement,
    CannotConvertNullOrUndefinedToObject,
    ArrayIndexHasNoSetter,
    CannotAssignSymbolProperty,
    ArrayIndexIsNotWritable,
    IteratorNextResultIsNotAnObject,
    TypedArrayIsOutOfBounds,
    AsyncIteratorMethodIsNotCallable,
    AsyncIteratorMethodDidNotReturnAnObject,
    AsyncFromSyncIteratorResultIsNotAnObject,
    IteratorHelperReceiverIsInvalid,
    IteratorHelperIsAlreadyExecuting,
    RegExpStringIteratorIsNotAHelper,
    IteratorNextMethodIsNotCallable,
    FlatMapResultIsNotAnObject,
    IteratorConcatStateIsInvalid,
    IteratorHelperReceiverIsNotAnObject,
    IteratorWrapperReceiverIsInvalid,
    ValueIsNotIterable,
    IteratorInputMustBeAnObjectOrAnAllowedString,
    IteratorPrototypeSetterRequiresAnObject,
    CannotAssignToIteratorPrototypeIntrinsic,
    UnsupportedIteratorStaticMethod,
    SymbolIteratorIsUnavailable,
    IteratorConcatRequiresAnObject,
    IteratorConcatIteratorMethodIsNotCallable,
    ReduceOfEmptyIteratorWithNoInitialValue,
    IteratorPrototypeSymbolDispose,
    InvalidRegExpStringIterator,
    IteratorZipRequiresAnObject,
    IteratorReceiverIsNotAnObject,
    IteratorZipIteratorsHaveDifferentLengths,
    IteratorZipOptionsMustBeAnObject,
    IteratorZipModeIsInvalid,
    IteratorZipPaddingMustBeAnObject,
    IntlAndTemporalAreNotLinkedIntoThisImage,
    CannotDefineLazyDataProperty,
    AttemptToIndexAValue,
    LoopInGettable,
    AttemptToNewindexAValue,
    LoopInSettable,
    AttemptToIndexANonTableValue,
    AttemptToGetLengthOfValue,
    ModuleCompletionPromiseIsUnavailable,
    MainModuleNamespaceIsUnavailable,
    DeferredModuleMetadataIsUnavailable,
    StaticModuleRequestWasNotResolved,
    ModuleRecordDisappearedDuringEvaluation,
    ModuleRecordWasNotEvaluating,
    StaticModuleMetadataIsUnavailable,
    ModuleNamespaceAllocationFailed,
    DeferredModuleIsNotReadyForSynchronousEvaluation,
    DeferredModuleRecordIsUnavailable,
    SyntheticModuleHasNoDefaultExport,
    SyntheticModuleRecordIsUnavailable,
    HostDidNotResolveDynamicImportModule,
    DynamicModuleEvaluationDidNotCreateAModuleRecord,
    DynamicImportOptionsMustBeAnObject,
    DynamicImportAttributesMustBeAnObject,
    DynamicImportAttributeValuesMustBeStrings,
    JSONModuleImportRequiresAJsonTypeAttribute,
    DynamicImportModuleEvaluationIsUnsupported,
    ModuleProgramStoreIsFull,
    SourceImportBindingIsUnavailable,
    SourceImportSlotIsUnavailable,
    SourceImportValueIsUnavailable,
    ModuleEvaluationPromiseIsUnavailable,
    TopLevelAwaitDidNotCompleteDuringModuleEvaluation,
    ModuleRecordDisappearedDuringAsynchronousEvaluation,
    ModuleExportBindingIsUnavailable,
    ModuleExportSlotIsUnavailable,
    ModuleEnvironmentIsUnavailable,
    ModuleProgramIsUnavailable,
    ModuleImportSlotIsUnavailable,
    ModuleImportWasNotResolved,
    DeferredModuleNamespaceIsUnavailable,
    ModuleImportWasNotEvaluated,
    ModuleNamespaceIsUnavailableDuringLinking,
    ModuleNamespaceRequired,
    EvaluatedModuleNamespaceIsInvalid,
    UnsupportedDynamicImportType,
    SyntheticModuleIsNotReadyForSynchronousEvaluation,
    ModuleWasNotBeingInstantiated,
    UnsupportedStaticModuleTypeAttribute,
    ModuleExportPropertyIsUnavailable,
    MathSumPreciseRequiresNumberValues,
    NumberMethodCalledOnIncompatibleReceiver,
    CannotAddPrivateFieldToANonExtensibleObject,
    CannotAssignPropertyThroughProxy,
    CannotDeleteNonConfigurableArrayElement,
    AttemptToIndexANonObjectValue,
    ArrayReceiverIsNotArray,
    CannotAssignProperty,
    DefinePropertiesTargetIsNotAnObject,
    PropertyDescriptorIsNotAnObject,
    AccessorDescriptorMustBeCallable,
    PropertyDescriptorCannotMixAccessorAndDataFields,
    ProxyGetOwnPropertyDescriptorTrapIsNotCallable,
    ProxyGetOwnPropertyDescriptorTrapMustReturnAnObjectOrUndefined,
    ProxyGetOwnPropertyDescriptorTrapCannotHideATargetProperty,
    ProxyGetOwnPropertyDescriptorTrapReturnedAnIncompatibleDescriptor,
    CannotAddPrivateFieldToANonObject,
    CannotAddPrivateMethodToANonExtensibleObject,
    ProxySetTrapIsNotCallable,
    PrivateMemberIsNotPresentOnThisObject,
    ProxyGetTrapIsNotCallable,
    ProxyGetTrapReturnedADifferentValueForAFrozenProperty,
    ProxyGetTrapReturnedAValueForAnAccessorWithoutAGetter,
    ProxySetTrapChangedAFrozenTargetProperty,
    ProxySetTrapAcceptedAPropertyWithoutASetter,
    DeleteTargetIsNotAnObject,
    ProxyGetPrototypeOfTrapIsNotCallable,
    ProxyGetPrototypeOfTrapMustReturnAnObjectOrNull,
    ProxyGetPrototypeOfTrapChangedANonExtensibleTarget,
    ObjectPrototypeIsNotAnObject,
    CannotSetObjectPrototype,
    CannotPreventObjectExtensions,
    ProxyIsExtensibleTrapIsNotCallable,
    ProxyIsExtensibleTrapDisagreedWithTarget,
    ProxyPreventExtensionsTrapIsNotCallable,
    ProxyPreventExtensionsTrapDidNotMakeTargetNonExtensible,
    ProxyDeletePropertyTrapIsNotCallable,
    ProxySetPrototypeOfTrapIsNotCallable,
    ProxySetPrototypeOfTrapChangedANonExtensibleTarget,
    ProxyDefinePropertyTrapReturnedAnIncompatibleDescriptor,
    ProxyDefinePropertyTrapIntroducedANonConfigurableProperty,
    ProxyDefinePropertyTrapChangedANonWritableTargetProperty,
    ObjectHasOwnTargetIsNullish,
    ObjectFromEntriesEntryIsNotAnObject,
    AccessorIsNotCallable,
    ToStringIsNotCallable,
    ProxyOwnKeysTrapIsNotCallable,
    ProxyOwnKeysTrapChangedTheKeysOfASealedTarget,
    ProxyOwnKeysResultContainsDuplicateKeys,
    ArrayLikeListMustBeAnObject,
    ArrayLikeListIsTooLarge,
    ArrayLikeListContainsAnInvalidPropertyKey,
    ShadowRealmConstructorRequiresNew,
    TypedArrayConstructorRequiresNew,
    InvalidOwnedCloneBigInt,
    OwnedViewNeedsArrayBuffer,
    InvalidOwnedViewBacking,
    UnknownOwnedViewKind,
    UnknownOwnedErrorKind,
    SearchStringCannotBeARegExp,
    StringMethodCalledOnIncompatibleReceiver,
    NumberPrototypeValueOfCalledOnIncompatibleReceiver,
    BooleanPrototypeValueOfCalledOnIncompatibleReceiver,
    BooleanPrototypeToStringCalledOnIncompatibleReceiver,
    DefinePropertyTargetIsNotAnObject,
    CannotDefineProperty,
    ProxyDefinePropertyTrapIsNotCallable,
    CannotAccessARevokedProxy,
    ProxyApplyTrapIsNotCallable,
    ProxyConstructTrapIsNotCallable,
    ProxyConstructTrapMustReturnAnObject,
    ProxyTargetIsNotAConstructor,
    CannotConvertNullishSuperBaseToObject,
    ReflectTargetIsNotAnObject,
    CannotAssignSuperProperty,
    ReflectApplyTargetIsNotCallable,
    TargetIsNotAConstructor,
    ReflectPrototypeIsNotAnObject,
    RegExpLegacyAccessorCalledOnIncompatibleReceiver,
    RegExpPrototypeCompileCalledOnIncompatibleReceiver,
    FlagsCannotBeSuppliedWhenPatternIsARegExp,
    RegExpPrototypeTestCalledOnNonObject,
    RegExpMethodCalledOnIncompatibleReceiver,
    RegExpLegacyMatchStateIsUnavailable,
    RegExpAccessorCalledOnIncompatibleReceiver,
    RegExpPrototypeFlagsCalledOnNonObject,
    RegExpPrototypeToStringCalledOnIncompatibleReceiver,
    RegExpEscapeRequiresAStringValue,
    RegExpPrototypeSearchCalledOnNonObject,
    RegExpPrototypeMatchAllReceiverIsNotAnObject,
    RegExpMatchSymbolIsUnavailable,
    RegExpPrototypeMatchCalledOnNonObject,
    RegExpExecResultIsNotAnObject,
    RegExpExecIsNotCallable,
    RegExpPrototypeReplaceReceiverIsNotAnObject,
    RegExpPrototypeSplitReceiverIsNotAnObject,
    RegExpConstructorIsNotAnObject,
    RegExpSpeciesIsNotAConstructor,
    AttemptToCompareValues,
    RightHandSideOfInIsNotAnObject,
    ProxyHasTrapIsNotCallable,
    RightHandSideOfInstanceofIsNotAnObject,
    HasInstanceIsNotCallable,
    RightHandSideOfInstanceofIsNotCallable,
    InstanceofPrototypeIsNotAnObject,
    ShadowRealmPrototypeEvaluateCalledOnIncompatibleReceiver,
    ShadowRealmEvaluationMustReturnAPrimitive,
    ShadowRealmEvaluationThrewAnException,
    ShadowRealmPrototypeImportValueCalledOnIncompatibleReceiver,
    ShadowRealmPrototypeImportValueExportNameMustBeAString,
    RegExpSplitSymbolIsUnavailable,
    StringSplitMethodIsNotCallable,
    RegExpMethodSymbolIsUnavailable,
    RegExpMethodIsNotCallable,
    RegExpMatchAllSymbolIsUnavailable,
    StringPrototypeMatchAllRequiresAGlobalRegExp,
    MatchAllIsNotCallable,
    RegExpReplaceSymbolIsUnavailable,
    StringReplaceMethodIsNotCallable,
    StringPrototypeReplaceAllRequiresAGlobalRegExp,
    SymbolKeyForArgumentIsNotASymbol,
    TypedArrayBackingBufferIsImmutable,
    TypedArrayReceiverIsInvalid,
    TypedArraySourceIsInvalid,
    UintArrayBaseHexMethodRequiresAUintArrayReceiver,
    UintArrayBufferIsImmutable,
    UintArrayBufferIsDetached,
    UintArrayBaseHexInputMustBeAString,
    InvalidUintArrayLastChunkHandlingOption,
    InvalidUintArrayAlphabetOption,
    UintArrayOptionMustBeAString,
    TypedArrayConstructorResultIsNotWritable,
    TypedArraySourceIsNotValid,
    TypedArraySpeciesSourceIsInvalid,
    TypedArraySpeciesIsNotAConstructor,
    TypedArraySpeciesResultIsNotATypedArray,
    TypedArraySpeciesContentTypeDiffers,
    StructuredCloneOptionsMustBeAnObject,
    StructuredCloneTransferMustBeAnIterableObject,
    CannotDeclareGlobalFunction,
    CannotDeclareGlobalVar,
    WebAssemblyTagDescriptorMustBeAnObject,
    WebAssemblyTagInvalidParameterType,
}

impl std::fmt::Display for Expected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::AgentStartExpectsAString => "agent.start expects a string",
            Self::AgentReceiveBroadcastExpectsACallback => {
                "agent.receiveBroadcast expects a callback"
            }
            Self::AgentSetTimeoutExpectsACallback => "agent.setTimeout expects a callback",
            Self::CannotDeleteArrayLikeProperty => "cannot delete array-like property",
            Self::ArrayLengthIsNotWritable => "array length is not writable",
            Self::CannotSetArrayLength => "cannot set array length",
            Self::CannotSetArrayLikeLength => "cannot set array-like length",
            Self::ArrayLikeLengthExceedsSafeInteger => "array-like length exceeds safe integer",
            Self::ArrayConcatIndexExceedsSafeInteger => "array concat index exceeds safe integer",
            Self::ArrayConcatLengthExceedsSafeInteger => "array concat length exceeds safe integer",
            Self::ArraySpeciesIsNotAConstructor => "array species is not a constructor",
            Self::SpliceResultExceedsSafeInteger => "splice result exceeds safe integer",
            Self::CannotDeleteArrayLikeElement => "cannot delete array-like element",
            Self::RevokedProxy => "revoked proxy",
            Self::FlatMapCallbackIsNotCallable => "flatMap callback is not callable",
            Self::FlattenedArrayIndexExceedsSafeInteger => {
                "flattened array index exceeds safe integer"
            }
            Self::ArrayCallbackReceiverIsNullish => "array callback receiver is nullish",
            Self::TypedArrayCallbackReceiverIsInvalid => "typed array callback receiver is invalid",
            Self::ArrayCallbackIsNotCallable => "array callback is not callable",
            Self::ReduceOfEmptyArrayWithNoInitialValue => {
                "reduce of empty array with no initial value"
            }
            Self::TypedArrayLastIndexOfReceiverIsInvalid => {
                "typed array lastIndexOf receiver is invalid"
            }
            Self::ToLocaleStringIsNotCallable => "toLocaleString is not callable",
            Self::CannotCreateDataProperty => "cannot create data property",
            Self::SortComparatorIsNotCallable => "sort comparator is not callable",
            Self::TypedArrayOfReceiverIsNotAConstructor => {
                "typed array of receiver is not a constructor"
            }
            Self::TypedArrayConstructorReturnedInvalidResult => {
                "typed array constructor returned invalid result"
            }
            Self::TypedArrayFromReceiverIsNotAConstructor => {
                "typed array from receiver is not a constructor"
            }
            Self::ArrayFromMapFunctionIsNotCallable => "Array.from map function is not callable",
            Self::IteratorMethodIsNotCallable => "iterator method is not callable",
            Self::IteratorMethodDidNotReturnAnObject => "iterator method did not return an object",
            Self::ArrayFromAsyncMapperIsNotCallable => "Array.fromAsync mapper is not callable",
            Self::IteratorResultIsNotAnObject => "iterator result is not an object",
            Self::CannotSetResultLength => "cannot set result length",
            Self::AtomicsWaitNotifyRequiresIntArrayOrBigIntArray => {
                "Atomics wait/notify requires Int32Array or BigInt64Array"
            }
            Self::SharedBackingDisappeared => "Shared backing disappeared",
            Self::AtomicsWaitCannotBlockInThisAgent => "Atomics.wait cannot block in this agent",
            Self::SharedWaitFailed => "Shared wait failed",
            Self::SharedNotifyFailed => "Shared notify failed",
            Self::SharedAtomicAccessFailed => "Shared atomic access failed",
            Self::UnsupportedSharedAtomicOperation => "Unsupported shared atomic operation",
            Self::SharedAsyncWaitFailed => "Shared async wait failed",
            Self::CannotCreateAsyncWaitResult => "Cannot create async wait result",
            Self::AtomicsRequiresAnIntegerTypedArray => "Atomics requires an integer typed array",
            Self::AtomicsRequiresAnAttachedIntegerTypedArray => {
                "Atomics requires an attached integer typed array"
            }
            Self::AtomicsOperationRequiresAWritableBuffer => {
                "Atomics operation requires a writable buffer"
            }
            Self::AtomicsBigIntElementIsInvalid => "Atomics BigInt element is invalid",
            Self::InvalidAtomicBigInt => "Invalid atomic BigInt",
            Self::AtomicsWaitRequiresSharedIntArrayOrBigIntArray => {
                "Atomics wait requires shared Int32Array or BigInt64Array"
            }
            Self::AtomicsWaitCannotBlockIndefinitely => "Atomics.wait cannot block indefinitely",
            Self::AtomicsNotifyRequiresIntArrayOrBigIntArray => {
                "Atomics.notify requires Int32Array or BigInt64Array"
            }
            Self::BigIntPrototypeValueOfCalledOnIncompatibleReceiver => {
                "BigInt.prototype.valueOf called on incompatible receiver"
            }
            Self::InvalidBigIntReceiver => "invalid BigInt receiver",
            Self::BigIntAsNRequiresBits => "BigInt.asN requires bits",
            Self::FunctionBelongsToAnUnavailableProgram => {
                "function belongs to an unavailable program"
            }
            Self::ClassConstructorCannotBeCalledWithoutNew => {
                "class constructor cannot be called without new"
            }
            Self::ConstructorIsNotAUserFunction => "constructor is not a user function",
            Self::AssignmentToFunctionNameBinding => "assignment to function name binding",
            Self::AssignmentToConstantVariable => "Assignment to constant variable.",
            Self::CannotAssignToReadOnlyGlobalBinding => {
                "cannot assign to read-only global binding"
            }
            Self::ClassExtendsValueIsNotAConstructorOrNull => {
                "Class extends value is not a constructor or null"
            }
            Self::CannotConvertASymbolValueToANumber => "Cannot convert a Symbol value to a number",
            Self::CannotConvertASymbolValueToAString => "Cannot convert a Symbol value to a string",
            Self::SymbolToPrimitiveIsNotCallable => "Symbol.toPrimitive is not callable",
            Self::CannotConvertObjectToPrimitiveValue => "Cannot convert object to primitive value",
            Self::NewTargetIsNotAConstructor => "newTarget is not a constructor",
            Self::FunctionIndexIsOutsideItsProgram => "function index is outside its program",
            Self::InvalidBoundFunction => "invalid bound function",
            Self::DerivedConstructorMayOnlyReturnAnObjectOrUndefined => {
                "derived constructor may only return an object or undefined"
            }
            Self::SuperclassIsNotAConstructor => "superclass is not a constructor",
            Self::AbstractModuleSourceCannotBeConstructed => {
                "AbstractModuleSource cannot be constructed"
            }
            Self::IteratorConstructorCannotBeCalledOrConstructed => {
                "Iterator constructor cannot be called or constructed"
            }
            Self::ProxyTargetMustBeAnObject => "Proxy target must be an object",
            Self::ProxyHandlerMustBeAnObject => "Proxy handler must be an object",
            Self::TypedArrayIsAnAbstractConstructor => "TypedArray is an abstract constructor",
            Self::BigIntCannotBeCalledWithNew => "BigInt cannot be called with new",
            Self::SymbolIsNotAConstructor => "Symbol is not a constructor",
            Self::CannotUseADetachedArrayBuffer => "Cannot use a detached ArrayBuffer",
            Self::ForStepIsZero => "'for' step is zero",
            Self::DataViewMethodCalledOnIncompatibleReceiver => {
                "DataView method called on incompatible receiver"
            }
            Self::DataViewAccessorCalledOnIncompatibleReceiver => {
                "DataView accessor called on incompatible receiver"
            }
            Self::DetachedDataView => "Detached DataView",
            Self::CannotWriteToAnImmutableArrayBuffer => "Cannot write to an immutable ArrayBuffer",
            Self::DataViewIsOutOfBounds => "DataView is out of bounds",
            Self::DataViewBufferIsInvalid => "DataView buffer is invalid",
            Self::CannotConvertUndefinedOrNullToObject => {
                "Cannot convert undefined or null to object"
            }
            Self::DatePrototypeSymbolToPrimitiveRequiresAnObject => {
                "Date.prototype[Symbol.toPrimitive] requires an object"
            }
            Self::InvalidHint => "Invalid hint",
            Self::DateMethodCalledOnIncompatibleReceiver => {
                "Date method called on incompatible receiver"
            }
            Self::DisposableStackReceiverIsInvalid => "DisposableStack receiver is invalid",
            Self::AsyncDisposableStackReceiverIsInvalid => {
                "AsyncDisposableStack receiver is invalid"
            }
            Self::AsyncIteratorReturnIsNotCallable => "AsyncIterator return is not callable",
            Self::UsingValueIsNotAnObject => "using value is not an object",
            Self::DisposeMethodIsNotCallable => "dispose method is not callable",
            Self::AwaitUsingValueIsNotAnObject => "await using value is not an object",
            Self::AsyncDisposeMethodIsNotCallable => "async dispose method is not callable",
            Self::DisposableStackAdoptCallbackIsNotCallable => {
                "DisposableStack.adopt callback is not callable"
            }
            Self::DisposableStackDeferCallbackIsNotCallable => {
                "DisposableStack.defer callback is not callable"
            }
            Self::AssignmentToImmutableBinding => "assignment to immutable binding",
            Self::CannotWriteTypedArrayIndex => "cannot write typed array index",
            Self::ErrorPrototypeToStringCalledOnNullishValue => {
                "Error.prototype.toString called on nullish value"
            }
            Self::ErrorPrototypeToStringCalledOnNonObjectValue => {
                "Error.prototype.toString called on non-object value"
            }
            Self::DynamicProgramStoreIsFull => "dynamic program store is full",
            #[cfg(not(feature = "lane"))]
            Self::DynamicSourceCompilationRequiresTheInterpreter => {
                "dynamic source compilation requires the interpreter"
            }
            Self::DynamicProgramIsUnavailable => "dynamic program is unavailable",
            Self::DynamicFunctionBodyIsUnavailable => "dynamic Function body is unavailable",
            Self::HostStackFormatterRootExpired => "Host stack formatter root expired",
            Self::InvalidArgument => "invalid_argument",
            Self::ErrorCaptureStackTraceTargetMustBeAnObject => {
                "Error.captureStackTrace target must be an object"
            }
            Self::NativeGuestCodeRequiredSourceCompilationIsUnavailable => {
                "native guest code required: source compilation is unavailable"
            }
            Self::AttemptToPerformArithmeticOnANonNumber => {
                "attempt to perform arithmetic on a non-number"
            }
            Self::NumberHasNoIntegerRepresentation => "number has no integer representation",
            Self::AttemptToConcatenateANonStringValue => {
                "attempt to concatenate a non-string value"
            }
            Self::FinalizationRegistryCallbackIsNotCallable => {
                "FinalizationRegistry callback is not callable"
            }
            Self::InvalidFinalizationNative => "invalid finalization native",
            Self::FinalizationRegistryTargetAndHeldValueMustDiffer => {
                "FinalizationRegistry target and held value must differ"
            }
            Self::InvalidFinalizationRegistryReceiver => "invalid FinalizationRegistry receiver",
            Self::DelegatedIteratorMethodIsNotCallable => {
                "delegated iterator method is not callable"
            }
            Self::IteratorReturnMethodIsNotCallable => "iterator return method is not callable",
            Self::DelegatedIteratorHasNoThrowMethod => "delegated iterator has no throw method",
            Self::GeneratorIsAlreadyExecuting => "Generator is already executing",
            Self::IteratorReturnResultIsNotAnObject => "iterator return result is not an object",
            Self::IteratorThrowMethodIsNotCallable => "iterator throw method is not callable",
            Self::IteratorThrowResultIsNotAnObject => "iterator throw result is not an object",
            Self::GroupByCallbackIsNotCallable => "groupBy callback is not callable",
            Self::GroupByIterationExceedsTheSafeIntegerLimit => {
                "groupBy iteration exceeds the safe integer limit"
            }
            Self::CannotDefineArrayLiteralElement => "cannot define array literal element",
            Self::CannotConvertNullOrUndefinedToObject => {
                "cannot convert null or undefined to object"
            }
            Self::ArrayIndexHasNoSetter => "array index has no setter",
            Self::CannotAssignSymbolProperty => "cannot assign symbol property",
            Self::ArrayIndexIsNotWritable => "array index is not writable",
            Self::IteratorNextResultIsNotAnObject => "iterator next result is not an object",
            Self::TypedArrayIsOutOfBounds => "typed array is out of bounds",
            Self::AsyncIteratorMethodIsNotCallable => "async iterator method is not callable",
            Self::AsyncIteratorMethodDidNotReturnAnObject => {
                "async iterator method did not return an object"
            }
            Self::AsyncFromSyncIteratorResultIsNotAnObject => {
                "async-from-sync iterator result is not an object"
            }
            Self::IteratorHelperReceiverIsInvalid => "iterator helper receiver is invalid",
            Self::IteratorHelperIsAlreadyExecuting => "iterator helper is already executing",
            Self::RegExpStringIteratorIsNotAHelper => "RegExp string iterator is not a helper",
            Self::IteratorNextMethodIsNotCallable => "iterator next method is not callable",
            Self::FlatMapResultIsNotAnObject => "flatMap result is not an object",
            Self::IteratorConcatStateIsInvalid => "Iterator.concat state is invalid",
            Self::IteratorHelperReceiverIsNotAnObject => {
                "iterator helper receiver is not an object"
            }
            Self::IteratorWrapperReceiverIsInvalid => "iterator wrapper receiver is invalid",
            Self::ValueIsNotIterable => "value is not iterable",
            Self::IteratorInputMustBeAnObjectOrAnAllowedString => {
                "iterator input must be an object or an allowed string"
            }
            Self::IteratorPrototypeSetterRequiresAnObject => {
                "Iterator prototype setter requires an object"
            }
            Self::CannotAssignToIteratorPrototypeIntrinsic => {
                "Cannot assign to Iterator.prototype intrinsic"
            }
            Self::UnsupportedIteratorStaticMethod => "unsupported Iterator static method",
            Self::SymbolIteratorIsUnavailable => "Symbol.iterator is unavailable",
            Self::IteratorConcatRequiresAnObject => "Iterator.concat requires an object",
            Self::IteratorConcatIteratorMethodIsNotCallable => {
                "Iterator.concat iterator method is not callable"
            }
            Self::ReduceOfEmptyIteratorWithNoInitialValue => {
                "reduce of empty iterator with no initial value"
            }
            Self::IteratorPrototypeSymbolDispose => "Iterator.prototype[Symbol.dispose]",
            Self::InvalidRegExpStringIterator => "invalid RegExp string iterator",
            Self::IteratorZipRequiresAnObject => "Iterator.zip requires an object",
            Self::IteratorReceiverIsNotAnObject => "iterator receiver is not an object",
            Self::IteratorZipIteratorsHaveDifferentLengths => {
                "Iterator.zip iterators have different lengths"
            }
            Self::IteratorZipOptionsMustBeAnObject => "Iterator.zip options must be an object",
            Self::IteratorZipModeIsInvalid => "Iterator.zip mode is invalid",
            Self::IteratorZipPaddingMustBeAnObject => "Iterator.zip padding must be an object",
            Self::IntlAndTemporalAreNotLinkedIntoThisImage => {
                "Intl and Temporal are not linked into this image"
            }
            Self::CannotDefineLazyDataProperty => "cannot define lazy data property",
            Self::AttemptToIndexAValue => "attempt to index a value",
            Self::LoopInGettable => "loop in gettable",
            Self::AttemptToNewindexAValue => "attempt to newindex a value",
            Self::LoopInSettable => "loop in settable",
            Self::AttemptToIndexANonTableValue => "attempt to index a non-table value",
            Self::AttemptToGetLengthOfValue => "attempt to get length of value",
            Self::ModuleCompletionPromiseIsUnavailable => {
                "module completion promise is unavailable"
            }
            Self::MainModuleNamespaceIsUnavailable => "main module namespace is unavailable",
            Self::DeferredModuleMetadataIsUnavailable => "deferred module metadata is unavailable",
            Self::StaticModuleRequestWasNotResolved => "static module request was not resolved",
            Self::ModuleRecordDisappearedDuringEvaluation => {
                "module record disappeared during evaluation"
            }
            Self::ModuleRecordWasNotEvaluating => "module record was not evaluating",
            Self::StaticModuleMetadataIsUnavailable => "static module metadata is unavailable",
            Self::ModuleNamespaceAllocationFailed => "module namespace allocation failed",
            Self::DeferredModuleIsNotReadyForSynchronousEvaluation => {
                "deferred module is not ready for synchronous evaluation"
            }
            Self::DeferredModuleRecordIsUnavailable => "deferred module record is unavailable",
            Self::SyntheticModuleHasNoDefaultExport => "synthetic module has no default export",
            Self::SyntheticModuleRecordIsUnavailable => "synthetic module record is unavailable",
            Self::HostDidNotResolveDynamicImportModule => {
                "host did not resolve dynamic import module"
            }
            Self::DynamicModuleEvaluationDidNotCreateAModuleRecord => {
                "dynamic module evaluation did not create a module record"
            }
            Self::DynamicImportOptionsMustBeAnObject => "dynamic import options must be an object",
            Self::DynamicImportAttributesMustBeAnObject => {
                "dynamic import attributes must be an object"
            }
            Self::DynamicImportAttributeValuesMustBeStrings => {
                "dynamic import attribute values must be strings"
            }
            Self::JSONModuleImportRequiresAJsonTypeAttribute => {
                "JSON module import requires a json type attribute"
            }
            Self::DynamicImportModuleEvaluationIsUnsupported => {
                "dynamic import module evaluation is unsupported"
            }
            Self::ModuleProgramStoreIsFull => "module program store is full",
            Self::SourceImportBindingIsUnavailable => "source import binding is unavailable",
            Self::SourceImportSlotIsUnavailable => "source import slot is unavailable",
            Self::SourceImportValueIsUnavailable => "source import value is unavailable",
            Self::ModuleEvaluationPromiseIsUnavailable => {
                "module evaluation promise is unavailable"
            }
            Self::TopLevelAwaitDidNotCompleteDuringModuleEvaluation => {
                "top-level await did not complete during module evaluation"
            }
            Self::ModuleRecordDisappearedDuringAsynchronousEvaluation => {
                "module record disappeared during asynchronous evaluation"
            }
            Self::ModuleExportBindingIsUnavailable => "module export binding is unavailable",
            Self::ModuleExportSlotIsUnavailable => "module export slot is unavailable",
            Self::ModuleEnvironmentIsUnavailable => "module environment is unavailable",
            Self::ModuleProgramIsUnavailable => "module program is unavailable",
            Self::ModuleImportSlotIsUnavailable => "module import slot is unavailable",
            Self::ModuleImportWasNotResolved => "module import was not resolved",
            Self::DeferredModuleNamespaceIsUnavailable => {
                "deferred module namespace is unavailable"
            }
            Self::ModuleImportWasNotEvaluated => "module import was not evaluated",
            Self::ModuleNamespaceIsUnavailableDuringLinking => {
                "module namespace is unavailable during linking"
            }
            Self::ModuleNamespaceRequired => "module namespace required",
            Self::EvaluatedModuleNamespaceIsInvalid => "evaluated module namespace is invalid",
            Self::UnsupportedDynamicImportType => "unsupported dynamic import type",
            Self::SyntheticModuleIsNotReadyForSynchronousEvaluation => {
                "synthetic module is not ready for synchronous evaluation"
            }
            Self::ModuleWasNotBeingInstantiated => "module was not being instantiated",
            Self::UnsupportedStaticModuleTypeAttribute => {
                "unsupported static module type attribute"
            }
            Self::ModuleExportPropertyIsUnavailable => "module export property is unavailable",
            Self::MathSumPreciseRequiresNumberValues => "Math.sumPrecise requires Number values",
            Self::NumberMethodCalledOnIncompatibleReceiver => {
                "Number method called on incompatible receiver"
            }
            Self::CannotAddPrivateFieldToANonExtensibleObject => {
                "Cannot add private field to a non-extensible object"
            }
            Self::CannotAssignPropertyThroughProxy => "cannot assign property through proxy",
            Self::CannotDeleteNonConfigurableArrayElement => {
                "cannot delete non-configurable array element"
            }
            Self::AttemptToIndexANonObjectValue => "attempt to index a non-object value",
            Self::ArrayReceiverIsNotArray => "array receiver is not array",
            Self::CannotAssignProperty => "cannot assign property",
            Self::DefinePropertiesTargetIsNotAnObject => "defineProperties target is not an object",
            Self::PropertyDescriptorIsNotAnObject => "property descriptor is not an object",
            Self::AccessorDescriptorMustBeCallable => "Accessor descriptor must be callable",
            Self::PropertyDescriptorCannotMixAccessorAndDataFields => {
                "Property descriptor cannot mix accessor and data fields"
            }
            Self::ProxyGetOwnPropertyDescriptorTrapIsNotCallable => {
                "proxy getOwnPropertyDescriptor trap is not callable"
            }
            Self::ProxyGetOwnPropertyDescriptorTrapMustReturnAnObjectOrUndefined => {
                "proxy getOwnPropertyDescriptor trap must return an object or undefined"
            }
            Self::ProxyGetOwnPropertyDescriptorTrapCannotHideATargetProperty => {
                "proxy getOwnPropertyDescriptor trap cannot hide a target property"
            }
            Self::ProxyGetOwnPropertyDescriptorTrapReturnedAnIncompatibleDescriptor => {
                "proxy getOwnPropertyDescriptor trap returned an incompatible descriptor"
            }
            Self::CannotAddPrivateFieldToANonObject => "Cannot add private field to a non-object",
            Self::CannotAddPrivateMethodToANonExtensibleObject => {
                "Cannot add private method to a non-extensible object"
            }
            Self::ProxySetTrapIsNotCallable => "proxy set trap is not callable",
            Self::PrivateMemberIsNotPresentOnThisObject => {
                "private member is not present on this object"
            }
            Self::ProxyGetTrapIsNotCallable => "proxy get trap is not callable",
            Self::ProxyGetTrapReturnedADifferentValueForAFrozenProperty => {
                "proxy get trap returned a different value for a frozen property"
            }
            Self::ProxyGetTrapReturnedAValueForAnAccessorWithoutAGetter => {
                "proxy get trap returned a value for an accessor without a getter"
            }
            Self::ProxySetTrapChangedAFrozenTargetProperty => {
                "proxy set trap changed a frozen target property"
            }
            Self::ProxySetTrapAcceptedAPropertyWithoutASetter => {
                "proxy set trap accepted a property without a setter"
            }
            Self::DeleteTargetIsNotAnObject => "delete target is not an object",
            Self::ProxyGetPrototypeOfTrapIsNotCallable => {
                "proxy getPrototypeOf trap is not callable"
            }
            Self::ProxyGetPrototypeOfTrapMustReturnAnObjectOrNull => {
                "proxy getPrototypeOf trap must return an object or null"
            }
            Self::ProxyGetPrototypeOfTrapChangedANonExtensibleTarget => {
                "proxy getPrototypeOf trap changed a non-extensible target"
            }
            Self::ObjectPrototypeIsNotAnObject => "Object prototype is not an object",
            Self::CannotSetObjectPrototype => "cannot set object prototype",
            Self::CannotPreventObjectExtensions => "cannot prevent object extensions",
            Self::ProxyIsExtensibleTrapIsNotCallable => "proxy isExtensible trap is not callable",
            Self::ProxyIsExtensibleTrapDisagreedWithTarget => {
                "proxy isExtensible trap disagreed with target"
            }
            Self::ProxyPreventExtensionsTrapIsNotCallable => {
                "proxy preventExtensions trap is not callable"
            }
            Self::ProxyPreventExtensionsTrapDidNotMakeTargetNonExtensible => {
                "proxy preventExtensions trap did not make target non-extensible"
            }
            Self::ProxyDeletePropertyTrapIsNotCallable => {
                "proxy deleteProperty trap is not callable"
            }
            Self::ProxySetPrototypeOfTrapIsNotCallable => {
                "proxy setPrototypeOf trap is not callable"
            }
            Self::ProxySetPrototypeOfTrapChangedANonExtensibleTarget => {
                "proxy setPrototypeOf trap changed a non-extensible target"
            }
            Self::ProxyDefinePropertyTrapReturnedAnIncompatibleDescriptor => {
                "proxy defineProperty trap returned an incompatible descriptor"
            }
            Self::ProxyDefinePropertyTrapIntroducedANonConfigurableProperty => {
                "proxy defineProperty trap introduced a non-configurable property"
            }
            Self::ProxyDefinePropertyTrapChangedANonWritableTargetProperty => {
                "proxy defineProperty trap changed a non-writable target property"
            }
            Self::ObjectHasOwnTargetIsNullish => "Object.hasOwn target is nullish",
            Self::ObjectFromEntriesEntryIsNotAnObject => {
                "Object.fromEntries entry is not an object"
            }
            Self::AccessorIsNotCallable => "accessor is not callable",
            Self::ToStringIsNotCallable => "toString is not callable",
            Self::ProxyOwnKeysTrapIsNotCallable => "proxy ownKeys trap is not callable",
            Self::ProxyOwnKeysTrapChangedTheKeysOfASealedTarget => {
                "proxy ownKeys trap changed the keys of a sealed target"
            }
            Self::ProxyOwnKeysResultContainsDuplicateKeys => {
                "proxy ownKeys result contains duplicate keys"
            }
            Self::ArrayLikeListMustBeAnObject => "array-like list must be an object",
            Self::ArrayLikeListIsTooLarge => "array-like list is too large",
            Self::ArrayLikeListContainsAnInvalidPropertyKey => {
                "array-like list contains an invalid property key"
            }
            Self::ShadowRealmConstructorRequiresNew => "ShadowRealm constructor requires 'new'",
            Self::TypedArrayConstructorRequiresNew => "typed array constructor requires new",
            Self::InvalidOwnedCloneBigInt => "Invalid owned clone BigInt",
            Self::OwnedViewNeedsArrayBuffer => "Owned view needs ArrayBuffer",
            Self::InvalidOwnedViewBacking => "Invalid owned view backing",
            Self::UnknownOwnedViewKind => "Unknown owned view kind",
            Self::UnknownOwnedErrorKind => "Unknown owned Error kind",
            Self::SearchStringCannotBeARegExp => "search string cannot be a RegExp",
            Self::StringMethodCalledOnIncompatibleReceiver => {
                "String method called on incompatible receiver"
            }
            Self::NumberPrototypeValueOfCalledOnIncompatibleReceiver => {
                "Number.prototype.valueOf called on incompatible receiver"
            }
            Self::BooleanPrototypeValueOfCalledOnIncompatibleReceiver => {
                "Boolean.prototype.valueOf called on incompatible receiver"
            }
            Self::BooleanPrototypeToStringCalledOnIncompatibleReceiver => {
                "Boolean.prototype.toString called on incompatible receiver"
            }
            Self::DefinePropertyTargetIsNotAnObject => "defineProperty target is not an object",
            Self::CannotDefineProperty => "cannot define property",
            Self::ProxyDefinePropertyTrapIsNotCallable => {
                "proxy defineProperty trap is not callable"
            }
            Self::CannotAccessARevokedProxy => "cannot access a revoked proxy",
            Self::ProxyApplyTrapIsNotCallable => "proxy apply trap is not callable",
            Self::ProxyConstructTrapIsNotCallable => "proxy construct trap is not callable",
            Self::ProxyConstructTrapMustReturnAnObject => {
                "proxy construct trap must return an object"
            }
            Self::ProxyTargetIsNotAConstructor => "proxy target is not a constructor",
            Self::CannotConvertNullishSuperBaseToObject => {
                "cannot convert nullish super base to object"
            }
            Self::ReflectTargetIsNotAnObject => "Reflect target is not an object",
            Self::CannotAssignSuperProperty => "cannot assign super property",
            Self::ReflectApplyTargetIsNotCallable => "Reflect.apply target is not callable",
            Self::TargetIsNotAConstructor => "target is not a constructor",
            Self::ReflectPrototypeIsNotAnObject => "Reflect prototype is not an object",
            Self::RegExpLegacyAccessorCalledOnIncompatibleReceiver => {
                "RegExp legacy accessor called on incompatible receiver"
            }
            Self::RegExpPrototypeCompileCalledOnIncompatibleReceiver => {
                "RegExp.prototype.compile called on incompatible receiver"
            }
            Self::FlagsCannotBeSuppliedWhenPatternIsARegExp => {
                "flags cannot be supplied when pattern is a RegExp"
            }
            Self::RegExpPrototypeTestCalledOnNonObject => {
                "RegExp.prototype.test called on non-object"
            }
            Self::RegExpMethodCalledOnIncompatibleReceiver => {
                "RegExp method called on incompatible receiver"
            }
            Self::RegExpLegacyMatchStateIsUnavailable => "RegExp legacy match state is unavailable",
            Self::RegExpAccessorCalledOnIncompatibleReceiver => {
                "RegExp accessor called on incompatible receiver"
            }
            Self::RegExpPrototypeFlagsCalledOnNonObject => {
                "RegExp.prototype.flags called on non-object"
            }
            Self::RegExpPrototypeToStringCalledOnIncompatibleReceiver => {
                "RegExp.prototype.toString called on incompatible receiver"
            }
            Self::RegExpEscapeRequiresAStringValue => "RegExp.escape requires a string value",
            Self::RegExpPrototypeSearchCalledOnNonObject => {
                "RegExp.prototype[@@search] called on non-object"
            }
            Self::RegExpPrototypeMatchAllReceiverIsNotAnObject => {
                "RegExp.prototype[@@matchAll] receiver is not an object"
            }
            Self::RegExpMatchSymbolIsUnavailable => "RegExp match symbol is unavailable",
            Self::RegExpPrototypeMatchCalledOnNonObject => {
                "RegExp.prototype[@@match] called on non-object"
            }
            Self::RegExpExecResultIsNotAnObject => "RegExp exec result is not an object",
            Self::RegExpExecIsNotCallable => "RegExp exec is not callable",
            Self::RegExpPrototypeReplaceReceiverIsNotAnObject => {
                "RegExp.prototype[@@replace] receiver is not an object"
            }
            Self::RegExpPrototypeSplitReceiverIsNotAnObject => {
                "RegExp.prototype[@@split] receiver is not an object"
            }
            Self::RegExpConstructorIsNotAnObject => "RegExp constructor is not an object",
            Self::RegExpSpeciesIsNotAConstructor => "RegExp species is not a constructor",
            Self::AttemptToCompareValues => "attempt to compare values",
            Self::RightHandSideOfInIsNotAnObject => "right-hand side of 'in' is not an object",
            Self::ProxyHasTrapIsNotCallable => "proxy has trap is not callable",
            Self::RightHandSideOfInstanceofIsNotAnObject => {
                "right-hand side of 'instanceof' is not an object"
            }
            Self::HasInstanceIsNotCallable => "@@hasInstance is not callable",
            Self::RightHandSideOfInstanceofIsNotCallable => {
                "right-hand side of 'instanceof' is not callable"
            }
            Self::InstanceofPrototypeIsNotAnObject => "instanceof prototype is not an object",
            Self::ShadowRealmPrototypeEvaluateCalledOnIncompatibleReceiver => {
                "ShadowRealm.prototype.evaluate called on incompatible receiver"
            }
            Self::ShadowRealmEvaluationMustReturnAPrimitive => {
                "ShadowRealm evaluation must return a primitive"
            }
            Self::ShadowRealmEvaluationThrewAnException => {
                "ShadowRealm evaluation threw an exception"
            }
            Self::ShadowRealmPrototypeImportValueCalledOnIncompatibleReceiver => {
                "ShadowRealm.prototype.importValue called on incompatible receiver"
            }
            Self::ShadowRealmPrototypeImportValueExportNameMustBeAString => {
                "ShadowRealm.prototype.importValue export name must be a string"
            }
            Self::RegExpSplitSymbolIsUnavailable => "RegExp split symbol is unavailable",
            Self::StringSplitMethodIsNotCallable => "String split method is not callable",
            Self::RegExpMethodSymbolIsUnavailable => "RegExp method symbol is unavailable",
            Self::RegExpMethodIsNotCallable => "RegExp method is not callable",
            Self::RegExpMatchAllSymbolIsUnavailable => "RegExp matchAll symbol is unavailable",
            Self::StringPrototypeMatchAllRequiresAGlobalRegExp => {
                "String.prototype.matchAll requires a global RegExp"
            }
            Self::MatchAllIsNotCallable => "@@matchAll is not callable",
            Self::RegExpReplaceSymbolIsUnavailable => "RegExp replace symbol is unavailable",
            Self::StringReplaceMethodIsNotCallable => "String replace method is not callable",
            Self::StringPrototypeReplaceAllRequiresAGlobalRegExp => {
                "String.prototype.replaceAll requires a global RegExp"
            }
            Self::SymbolKeyForArgumentIsNotASymbol => "symbol keyFor argument is not a symbol",
            Self::TypedArrayBackingBufferIsImmutable => "typed array backing buffer is immutable",
            Self::TypedArrayReceiverIsInvalid => "typed array receiver is invalid",
            Self::TypedArraySourceIsInvalid => "typed array source is invalid",
            Self::UintArrayBaseHexMethodRequiresAUintArrayReceiver => {
                "Uint8Array base64/hex method requires a Uint8Array receiver"
            }
            Self::UintArrayBufferIsImmutable => "Uint8Array buffer is immutable",
            Self::UintArrayBufferIsDetached => "Uint8Array buffer is detached",
            Self::UintArrayBaseHexInputMustBeAString => {
                "Uint8Array base64/hex input must be a string"
            }
            Self::InvalidUintArrayLastChunkHandlingOption => {
                "Invalid Uint8Array lastChunkHandling option"
            }
            Self::InvalidUintArrayAlphabetOption => "Invalid Uint8Array alphabet option",
            Self::UintArrayOptionMustBeAString => "Uint8Array option must be a string",
            Self::TypedArrayConstructorResultIsNotWritable => {
                "typed array constructor result is not writable"
            }
            Self::TypedArraySourceIsNotValid => "typed array source is not valid",
            Self::TypedArraySpeciesSourceIsInvalid => "typed array species source is invalid",
            Self::TypedArraySpeciesIsNotAConstructor => "typed array species is not a constructor",
            Self::TypedArraySpeciesResultIsNotATypedArray => {
                "typed array species result is not a typed array"
            }
            Self::TypedArraySpeciesContentTypeDiffers => "typed array species content type differs",
            Self::StructuredCloneOptionsMustBeAnObject => {
                "structuredClone options must be an object"
            }
            Self::StructuredCloneTransferMustBeAnIterableObject => {
                "structuredClone transfer must be an iterable object"
            }
            Self::CannotDeclareGlobalFunction => "cannot declare global function",
            Self::CannotDeclareGlobalVar => "cannot declare global var",
            Self::WebAssemblyTagDescriptorMustBeAnObject => {
                "WebAssembly.Tag(): descriptor must be an object"
            }
            Self::WebAssemblyTagInvalidParameterType => "WebAssembly.Tag(): invalid parameter type",
        })
    }
}

impl Vm {
    /// Returns `value` when it is object-like; otherwise the TypeError that `what` names.
    pub(in crate::vm) fn require_object(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        what: Expected,
    ) -> Result<Value, JsError> {
        if self.is_object_like(value) {
            Ok(value)
        } else {
            Err(self.expected_error(p, what))
        }
    }

    /// The TypeError that reports `what` as not satisfied.
    pub(in crate::vm) fn expected_error(&mut self, p: &ResidualProgram, what: Expected) -> JsError {
        self.type_error(p, what.to_string())
    }
}
