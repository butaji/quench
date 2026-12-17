//! The builtin function kinds: one `Native` per builtin, in discriminant order.

/// Declares `Native`, one entry per builtin function kind, in discriminant order. The order fixes
/// the discriminants that tables index and snapshots serialize, so entries never move. Each entry
/// may carry flags: `: unshared` marks a native that is not a shared function object (`Vm::native_value`
/// never builds it), and `: intl_temporal` marks an Intl or Temporal native the layer serves.
/// `Native::COUNT` is the list's length: `ALL`'s type states it, so a
/// list of another length does not compile.
macro_rules! natives {
    ($( $(#[$meta:meta])* $variant:ident $(: $($flag:ident)+)? ),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u16)]
        pub enum Native {
            $( $(#[$meta])* $variant, )*
        }

        impl Native {
            /// One past the last native's discriminant.
            pub const COUNT: u16 = Native::PrintError as u16 + 1;

            #[inline]
            pub const fn from_discriminant(index: u16) -> Option<Self> {
                if index >= Self::COUNT {
                    return None;
                }
                // SAFETY: Native is a fieldless repr(u16) enum with consecutive implicit
                // discriminants from zero to COUNT - 1.
                Some(unsafe { std::mem::transmute::<u16, Native>(index) })
            }

            /// Every native in discriminant order: `ALL[n as usize]` has discriminant `n`.
            pub const ALL: [Native; Native::COUNT as usize] = [$(Native::$variant),*];

            /// Each native's flag bits, by discriminant.
            const FLAGS: [u8; Native::COUNT as usize] = [$( 0 $( $( | natives!(@bit $flag) )+ )? ),*];

            /// The native whose code is `code`, the `u16` a function record keeps it as; `None` for a
            /// code no native takes.
            #[inline]
            pub const fn from_code(code: u16) -> Option<Self> {
                Self::from_discriminant(code)
            }

            /// This native's code: its discriminant, which `from_code` takes back.
            #[inline]
            pub const fn code(self) -> u16 {
                self as u16
            }

            /// Whether this native is a shared function object, which `Vm::native_value` builds on
            /// first read and every realm shares.
            #[inline]
            pub(crate) const fn has_shared_function(self) -> bool {
                Self::FLAGS[self as usize] & natives!(@bit unshared) == 0
            }

            /// Whether this native is an Intl or Temporal native the layer serves.
            #[inline]
            pub(crate) const fn is_intl_temporal(self) -> bool {
                Self::FLAGS[self as usize] & natives!(@bit intl_temporal) != 0
            }
        }
    };
    (@bit unshared) => { 1 };
    (@bit intl_temporal) => { 2 };
}

#[rustfmt::skip]
natives! {
    Print, HostDone, CreateRealm, IsHTMLDDA, EvalScript, CollectGarbage, RealmTypeError, Eval, Function,
    FunctionPrototype, FunctionPrototypeHasInstance, FunctionCaller, DynamicImport, AbstractModuleSource,
    AbstractModuleSourceToStringTag, ShadowRealm, ShadowRealmEvaluate, ShadowRealmImportValue, ShadowRealmImportValueFulfilled,
    ShadowRealmWrappedFunction, Object, ObjectKeys, ObjectValues, ObjectEntries, ObjectGetOwnPropertyNames,
    ObjectGetOwnPropertySymbols, ObjectGetOwnPropertyDescriptor, ObjectGetOwnPropertyDescriptors, ObjectFromEntries,
    ObjectIs, ObjectCreate, ObjectAssign, ObjectDefineProperty, ObjectDefineProperties, ObjectGetPrototypeOf,
    ObjectPreventExtensions, ObjectIsExtensible, ObjectSeal, ObjectIsSealed, ObjectFreeze, ObjectIsFrozen,
    ObjectGroupBy, ObjectSetPrototypeOf, ObjectHasOwn, ObjectPrototypeHasOwnProperty, ObjectPrototypePropertyIsEnumerable,
    ObjectPrototypeIsPrototypeOf, ObjectPrototypeLookupGetter, ObjectPrototypeLookupSetter, ObjectPrototypeDefineGetter,
    ObjectPrototypeDefineSetter, ObjectPrototypeProtoGetter, ObjectPrototypeProtoSetter, ObjectPrototypeToLocaleString,
    ObjectPrototypeToString, ObjectPrototypeValueOf, ReflectGet, ReflectHas, ReflectApply, ReflectGetOwnPropertyDescriptor,
    ReflectDefineProperty, ReflectDeleteProperty, ReflectPreventExtensions, ReflectIsExtensible, ReflectSet,
    SuperSet, ObjectLiteralPrototype, ObjectLiteralCreate, ReflectOwnKeys, ReflectGetPrototypeOf, ReflectSetPrototypeOf,
    ReflectConstruct, Proxy, ProxyRevocable, ProxyRevoke, LazyDataProperty: unshared, TemporalInitialize: unshared intl_temporal,
    JsonParse, JsonStringify, JsonRawJson, JsonIsRawJson, Array, TypedArray, TypedArrayFrom, TypedArrayOf,
    TypedArrayAt, TypedArrayLastIndexOf, TypedArraySort, TypedArrayToReversed, TypedArrayToSorted, TypedArrayWith,
    TypedArrayToLocaleString, TypedArrayBufferGetter, TypedArrayByteLengthGetter, TypedArrayByteOffsetGetter,
    TypedArrayLengthGetter, TypedArrayToStringTag, ArrayToLocaleString, ArraySpecies, ArrayFromAsync,
    ArrayFromAsyncFulfilled, ArrayFromAsyncRejected, ArrayIsArray, ArrayPush, ArrayPop, ArraySlice, ArrayIncludes,
    ArrayJoin, ArrayConcat, ArrayFlat, ArrayReverse, ArrayShift, ArrayUnshift, ArraySplice, ArrayFill,
    ArrayAt, ArrayLastIndexOf, ArrayIndexOf, ArrayCopyWithin, ArrayWith, ArrayForEach, ArrayMap, ArrayFilter,
    ArraySome, ArrayEvery, ArrayFind, ArrayFindIndex, ArrayFindLast, ArrayFindLastIndex, ArrayGroup,
    ArrayGroupToMap, ArrayFlatMap, ArrayReduce, ArrayReduceRight, TypedArrayForEach, TypedArrayMap, TypedArrayFilter,
    TypedArraySome, TypedArrayEvery, TypedArrayFind, TypedArrayFindIndex, TypedArrayFindLast, TypedArrayFindLastIndex,
    TypedArrayReduce, TypedArrayReduceRight, ArrayToReversed, ArrayToSpliced, ArraySort, ArrayToSorted,
    ArrayToString, ArrayKeys, ArrayValues, ArrayEntries, ArrayFrom, ArrayOf, ArrayBuffer, ArrayBufferSpecies,
    ArrayBufferSlice, ArrayBufferTransfer, ArrayBufferResize, ArrayBufferTransferToFixedLength, ArrayBufferTransferToImmutable,
    ArrayBufferSliceToImmutable, ArrayBufferByteLengthGetter, ArrayBufferDetachedGetter, ArrayBufferImmutableGetter,
    ArrayBufferMaxByteLengthGetter, ArrayBufferResizableGetter, SharedArrayBufferByteLengthGetter, SharedArrayBufferGrowableGetter,
    SharedArrayBufferMaxByteLengthGetter, ArrayBufferIsView, DetachArrayBuffer, ArrayIteratorNext, SharedArrayBuffer,
    SharedArrayBufferGrow, SharedArrayBufferSlice, AtomicsLoad, AtomicsStore, AtomicsAdd, AtomicsSub,
    AtomicsAnd, AtomicsOr, AtomicsXor, AtomicsExchange, AtomicsCompareExchange, AtomicsIsLockFree, AtomicsNotify,
    AtomicsWait, AtomicsWaitAsync, AtomicsPause, Uint8Array, Uint8ClampedArray, Uint16Array, Uint32Array,
    Int8Array, Int16Array, Int32Array, BigInt64Array, BigUint64Array, Float16Array, Float32Array, Float64Array,
    Uint8ArraySet, Uint8ArrayReverse, Uint8ArrayFill, Uint8ArrayCopyWithin, Uint8ArraySubarray, Uint8ArraySlice,
    Uint8ArrayIncludes, Uint8ArrayIndexOf, Uint8ArrayJoin, Uint8ArrayToString, Uint8ArrayKeys, Uint8ArrayValues,
    Uint8ArrayEntries, Uint8ArrayFromBase64, Uint8ArrayFromHex, Uint8ArraySetFromBase64, Uint8ArraySetFromHex,
    Uint8ArrayToBase64, Uint8ArrayToHex, DataView, DataViewGetUint8, DataViewSetUint8, DataViewGetInt8,
    DataViewSetInt8, DataViewGetUint16, DataViewSetUint16, DataViewGetInt16, DataViewSetInt16, DataViewGetUint32,
    DataViewSetUint32, DataViewGetInt32, DataViewSetInt32, DataViewGetFloat32, DataViewSetFloat32, DataViewGetFloat64,
    DataViewSetFloat64, DataViewGetFloat16, DataViewSetFloat16, DataViewGetBigInt64, DataViewSetBigInt64,
    DataViewGetBigUint64, DataViewSetBigUint64, DataViewBufferGetter, DataViewByteLengthGetter, DataViewByteOffsetGetter,
    Map, MapGet, MapSet, MapHas, MapDelete, MapClear, MapKeys, MapValues, MapEntries, MapForEach, MapGetOrInsert,
    MapGetOrInsertComputed, MapGroupBy, MapSizeGetter, Set, SetAdd, SetHas, SetDelete, SetClear, SetKeys,
    SetValues, SetEntries, SetForEach, SetSizeGetter, SetDifference, SetIntersection, SetSymmetricDifference,
    SetUnion, SetIsDisjointFrom, SetIsSubsetOf, SetIsSupersetOf, SetSpeciesGetter, Iterator, IteratorFrom,
    IteratorConcat, IteratorZip, IteratorZipKeyed, IteratorMap, IteratorFilter, IteratorTake, IteratorDrop,
    IteratorFlatMap, IteratorReduce, IteratorToArray, IteratorForEach, IteratorEvery, IteratorFind, IteratorSome,
    IteratorDispose, IteratorProtocolNext, IteratorProtocolReturn, IteratorHelperNext, IteratorHelperReturn,
    IteratorPrototypeConstructorGetter, IteratorPrototypeConstructorSetter, IteratorPrototypeToStringTagGetter,
    IteratorPrototypeToStringTagSetter, IteratorNext, StringIteratorNext, RegExpStringIteratorNext, IteratorClose,
    IteratorSelf, AsyncIteratorSelf, IteratorReturn, IteratorThrow, GeneratorNext, GeneratorReturn, GeneratorThrow,
    AsyncGeneratorNext, AsyncGeneratorReturn, AsyncGeneratorThrow, AsyncGeneratorReturnFulfilled, AsyncGeneratorReturnRejected,
    AsyncIteratorDispose, AsyncIteratorDisposeFulfilled, HostAgent, WeakMap, WeakMapGet, WeakMapSet,
    WeakMapHas, WeakMapDelete, WeakMapGetOrInsert, WeakMapGetOrInsertComputed, WeakSet, WeakSetAdd, WeakSetHas,
    WeakSetDelete, WeakRef, WeakRefDeref, FinalizationRegistry, FinalizationRegistryRegister, FinalizationRegistryUnregister,
    DisposableStack, AsyncDisposableStack, AsyncDisposableStackUse, AsyncDisposableStackAdopt, AsyncDisposableStackDefer,
    AsyncDisposableStackMove, AsyncDisposableStackDisposeAsync, AsyncDisposableStackDisposed, DisposableStackMove,
    DisposableStackDisposed, DisposableStackUse, DisposableStackAdopt, DisposableStackDefer, DisposableStackDispose,
    DisposableStackUseAsync, DisposableStackDisposeAsync, DisposableStackDisposeWithCompletion, DisposableStackDisposeAsyncWithCompletion,
    DisposableStackAsyncDisposalFulfilled, DisposableStackAsyncDisposalRejected, FunctionCall, FunctionApply,
    FunctionBind, FunctionBoundCall, FunctionToString, AsyncFunction, GeneratorFunction, AsyncGeneratorFunction,
    AsyncGeneratorDelegateReturnStart, Date, DateNow, DateGetTime, DateValueOf, DateGetTimezoneOffset,
    DateGetFullYear, DateGetMonth, DateGetDate, DateGetDay, DateGetHours, DateGetMinutes, DateGetSeconds,
    DateGetMilliseconds, DateGetUTCFullYear, DateGetUTCMonth, DateGetUTCDate, DateGetUTCDay, DateGetUTCHours,
    DateGetUTCMinutes, DateGetUTCSeconds, DateGetUTCMilliseconds, DateGetYear, DateSetTime, DateSetFullYear,
    DateSetMonth, DateSetUTCMonth, DateSetDate, DateSetUTCDate, DateSetUTCFullYear, DateSetHours, DateSetMinutes,
    DateSetSeconds, DateSetMilliseconds, DateSetUTCHours, DateSetUTCMinutes, DateSetUTCSeconds, DateSetUTCMilliseconds,
    DateSetYear, DateToString, DateToDateString, DateToTimeString, DateToUTCString, DateToLocaleString,
    DateToLocaleDateString, DateToLocaleTimeString, DateToISOString, DateToJSON, DateToPrimitive, DateToTemporalInstant,
    DateParse, DateUTC, Error, ErrorToString, ErrorIsError, ErrorCaptureStackTrace, ErrorStackGetter,
    ErrorStackSetter, CallSiteGetFileName, CallSiteGetThis, CallSiteGetFunctionName, CallSiteGetLineNumber,
    CallSiteGetColumnNumber, CallSiteGetTypeName, CallSiteGetMethodName, CallSiteIsEval, CallSiteGetEvalOrigin,
    CallSiteIsConstructor,
    // Named for `CallSite.prototype.isNative`, like every `<Builtin><Method>` variant.
    #[allow(clippy::enum_variant_names)]
    CallSiteIsNative, CallSiteToString, AggregateError, SuppressedError, EvalError, RangeError, ReferenceError,
    SyntaxError, TypeError, URIError, ThrowTypeError, RegExp, RegExpCompile, RegExpEscape, RegExpLegacyGetter,
    RegExpLegacySetter, RegExpToString, RegExpSymbolMatch, RegExpSymbolSearch, RegExpSymbolReplace, RegExpSymbolMatchAll,
    RegExpSymbolSplit, RegExpSpecies, RegExpExec, RegExpTest, RegExpGlobal, RegExpIgnoreCase, RegExpMultiline,
    RegExpDotAll, RegExpUnicode, RegExpUnicodeSets, RegExpSticky, RegExpHasIndices, RegExpSource, RegExpFlags,
    String, Boolean, BooleanToString, BooleanValueOf, Symbol, SymbolToString, SymbolToPrimitive, SymbolValueOf,
    SymbolDescriptionGetter, BigInt, BigIntValueOf, BigIntToString, BigIntToLocaleString, BigIntAsIntN,
    BigIntAsUintN, IntlNumberFormat: intl_temporal, IntlNumberFormatSupportedLocalesOf: intl_temporal, IntlNumberFormatFormatGetter: intl_temporal,
    IntlNumberFormatFormat: intl_temporal, IntlNumberFormatFormatToParts: intl_temporal, IntlNumberFormatFormatRange: intl_temporal, IntlNumberFormatFormatRangeToParts: intl_temporal,
    IntlNumberFormatResolvedOptions: intl_temporal, IntlGetCanonicalLocales: intl_temporal, IntlSupportedValuesOf: intl_temporal, IntlLocale: intl_temporal, IntlLocaleToString: intl_temporal,
    IntlLocaleMaximize: intl_temporal, IntlLocaleMinimize: intl_temporal, IntlLocaleGetCalendars: intl_temporal, IntlLocaleGetCollations: intl_temporal, IntlLocaleGetHourCycles: intl_temporal,
    IntlLocaleGetNumberingSystems: intl_temporal, IntlLocaleGetTimeZones: intl_temporal, IntlLocaleGetTextInfo: intl_temporal, IntlLocaleGetWeekInfo: intl_temporal,
    IntlLocaleBaseNameGetter: intl_temporal, IntlLocaleLanguageGetter: intl_temporal, IntlLocaleScriptGetter: intl_temporal, IntlLocaleRegionGetter: intl_temporal,
    IntlLocaleVariantsGetter: intl_temporal, IntlLocaleCalendarGetter: intl_temporal, IntlLocaleCollationGetter: intl_temporal, IntlLocaleHourCycleGetter: intl_temporal,
    IntlLocaleCaseFirstGetter: intl_temporal, IntlLocaleFirstDayOfWeekGetter: intl_temporal, IntlLocaleNumberingSystemGetter: intl_temporal, IntlLocaleNumericGetter: intl_temporal,
    IntlCollator: intl_temporal, IntlCollatorSupportedLocalesOf: intl_temporal, IntlCollatorCompareGetter: intl_temporal, IntlCollatorCompare: intl_temporal, IntlCollatorResolvedOptions: intl_temporal,
    IntlPluralRules, IntlPluralRulesSupportedLocalesOf: intl_temporal, IntlPluralRulesSelect: intl_temporal, IntlPluralRulesSelectRange: intl_temporal,
    IntlPluralRulesResolvedOptions: intl_temporal, IntlDateTimeFormat: intl_temporal, IntlDateTimeFormatFormatGetter: intl_temporal, IntlDateTimeFormatFormat: intl_temporal,
    IntlDateTimeFormatFormatToParts: intl_temporal, IntlDateTimeFormatFormatRange: intl_temporal, IntlDateTimeFormatFormatRangeToParts: intl_temporal,
    IntlDateTimeFormatSupportedLocalesOf: intl_temporal, IntlDateTimeFormatResolvedOptions: intl_temporal, IntlDisplayNames, IntlDisplayNamesOf: intl_temporal,
    IntlDisplayNamesResolvedOptions: intl_temporal, IntlDisplayNamesSupportedLocalesOf: intl_temporal, IntlDurationFormat, IntlDurationFormatFormatGetter: intl_temporal,
    IntlDurationFormatFormat: intl_temporal, IntlDurationFormatFormatToParts: intl_temporal, IntlDurationFormatResolvedOptions: intl_temporal, IntlDurationFormatSupportedLocalesOf: intl_temporal,
    IntlListFormat, IntlListFormatFormatGetter: intl_temporal, IntlListFormatFormat: intl_temporal, IntlListFormatFormatToParts: intl_temporal, IntlListFormatResolvedOptions: intl_temporal,
    IntlListFormatSupportedLocalesOf: intl_temporal, IntlRelativeTimeFormat: intl_temporal, IntlRelativeTimeFormatSupportedLocalesOf: intl_temporal,
    IntlRelativeTimeFormatFormat: intl_temporal, IntlRelativeTimeFormatFormatToParts: intl_temporal, IntlRelativeTimeFormatResolvedOptions: intl_temporal,
    IntlSegmenter, IntlSegmenterSupportedLocalesOf: intl_temporal, IntlSegmenterSegment: intl_temporal, IntlSegmenterResolvedOptions: intl_temporal,
    IntlSegmenterSegmentsIterator: intl_temporal, IntlSegmenterSegmentsContaining: intl_temporal, IntlSegmenterIteratorNext: intl_temporal, SymbolFor,
    SymbolKeyFor, StringCharCodeAt, StringSlice, StringCharAt, StringSubstring, StringSubstr, StringIncludes,
    StringStartsWith, StringEndsWith, StringIndexOf, StringLastIndexOf, StringToString, StringValueOf,
    StringLocaleCompare, StringToLocaleLowerCase, StringToLocaleUpperCase, StringReplace, StringSplit,
    StringTrim, StringTrimStart, StringTrimEnd, StringRepeat, StringPadStart, StringPadEnd, StringMatch,
    StringMatchAll, StringSearch, StringReplaceAll, StringAt, StringCodePointAt, StringToUpperCase, StringToLowerCase,
    StringConcat, StringNormalize, StringValues, StringAnchor, StringBig, StringBlink, StringBold, StringFixed,
    StringFontcolor, StringFontsize, StringItalics, StringLink, StringSmall, StringStrike, StringSub,
    StringSup, EncodeUri, EncodeUriComponent, DecodeUri, DecodeUriComponent, GlobalEscape, GlobalUnescape,
    StringFromCharCode, StringFromCodePoint, StringRaw, StringIsWellFormed, StringToWellFormed, ParseInt,
    TemporalToLocaleString: intl_temporal, TemporalDuration: intl_temporal, TemporalDurationFrom: intl_temporal, TemporalDurationCompare: intl_temporal, TemporalDurationAdd: intl_temporal,
    TemporalDurationSubtract: intl_temporal, TemporalDurationWith: intl_temporal, TemporalDurationAbs: intl_temporal, TemporalDurationNegated: intl_temporal, TemporalDurationTotal: intl_temporal,
    TemporalDurationRound: intl_temporal, TemporalDurationToString: intl_temporal, TemporalDurationToJSON: intl_temporal, TemporalDurationValueOf: intl_temporal,
    TemporalDurationYearsGetter: intl_temporal, TemporalDurationMonthsGetter: intl_temporal, TemporalDurationWeeksGetter: intl_temporal, TemporalDurationDaysGetter: intl_temporal,
    TemporalDurationHoursGetter: intl_temporal, TemporalDurationMinutesGetter: intl_temporal, TemporalDurationSecondsGetter: intl_temporal, TemporalDurationMillisecondsGetter: intl_temporal,
    TemporalDurationMicrosecondsGetter: intl_temporal, TemporalDurationNanosecondsGetter: intl_temporal, TemporalDurationSignGetter: intl_temporal,
    TemporalDurationBlankGetter: intl_temporal, TemporalPlainDate: intl_temporal, TemporalPlainDateFrom: intl_temporal, TemporalPlainDateCompare: intl_temporal,
    TemporalPlainDateCalendarIdGetter: intl_temporal, TemporalPlainDateYearGetter: intl_temporal, TemporalPlainDateMonthGetter: intl_temporal, TemporalPlainDateMonthCodeGetter: intl_temporal,
    TemporalPlainDateDayGetter: intl_temporal, TemporalPlainDateEraGetter: intl_temporal, TemporalPlainDateEraYearGetter: intl_temporal, TemporalPlainDateDayOfWeekGetter: intl_temporal,
    TemporalPlainDateDayOfYearGetter: intl_temporal, TemporalPlainDateWeekOfYearGetter: intl_temporal, TemporalPlainDateYearOfWeekGetter: intl_temporal,
    TemporalPlainDateDaysInWeekGetter: intl_temporal, TemporalPlainDateDaysInMonthGetter: intl_temporal, TemporalPlainDateDaysInYearGetter: intl_temporal,
    TemporalPlainDateMonthsInYearGetter: intl_temporal, TemporalPlainDateInLeapYearGetter: intl_temporal, TemporalPlainDateToString: intl_temporal,
    TemporalPlainDateToJSON: intl_temporal, TemporalPlainDateToLocaleString: intl_temporal, TemporalPlainDateToPlainDateTime: intl_temporal, TemporalPlainDateToPlainMonthDay: intl_temporal,
    TemporalPlainDateToPlainYearMonth: intl_temporal, TemporalPlainDateToZonedDateTime: intl_temporal, TemporalPlainDateEquals: intl_temporal, TemporalPlainDateWith: intl_temporal,
    TemporalPlainDateValueOf: intl_temporal, TemporalPlainDateWithCalendar: intl_temporal, TemporalPlainDateAdd: intl_temporal, TemporalPlainDateSubtract: intl_temporal,
    TemporalPlainDateUntil: intl_temporal, TemporalPlainDateSince: intl_temporal, TemporalPlainTime: intl_temporal, TemporalPlainTimeFrom: intl_temporal, TemporalPlainTimeCompare: intl_temporal,
    TemporalPlainTimeAdd: intl_temporal, TemporalPlainTimeSubtract: intl_temporal, TemporalPlainTimeEquals: intl_temporal, TemporalPlainTimeHourGetter: intl_temporal,
    TemporalPlainTimeMinuteGetter: intl_temporal, TemporalPlainTimeSecondGetter: intl_temporal, TemporalPlainTimeMillisecondGetter: intl_temporal,
    TemporalPlainTimeMicrosecondGetter: intl_temporal, TemporalPlainTimeNanosecondGetter: intl_temporal, TemporalPlainTimeValueOf: intl_temporal,
    TemporalPlainTimeRound: intl_temporal, TemporalPlainTimeUntil: intl_temporal, TemporalPlainTimeSince: intl_temporal, TemporalPlainTimeToString: intl_temporal,
    TemporalPlainTimeToJSON: intl_temporal, TemporalPlainTimeWith: intl_temporal, TemporalPlainMonthDay: intl_temporal, TemporalPlainMonthDayFrom: intl_temporal,
    TemporalPlainMonthDayCompare: intl_temporal, TemporalPlainMonthDayCalendarIdGetter: intl_temporal, TemporalPlainMonthDayDayGetter: intl_temporal,
    TemporalPlainMonthDayMonthCodeGetter: intl_temporal, TemporalPlainMonthDayEquals: intl_temporal, TemporalPlainMonthDayToString: intl_temporal,
    TemporalPlainMonthDayToJSON: intl_temporal, TemporalPlainMonthDayToLocaleString: intl_temporal, TemporalPlainMonthDayToPlainDate: intl_temporal,
    TemporalPlainMonthDayWith: intl_temporal, TemporalPlainMonthDayValueOf: intl_temporal, TemporalPlainYearMonth: intl_temporal, TemporalPlainYearMonthFrom: intl_temporal,
    TemporalPlainYearMonthCompare: intl_temporal, TemporalPlainYearMonthCalendarIdGetter: intl_temporal, TemporalPlainYearMonthYearGetter: intl_temporal,
    TemporalPlainYearMonthMonthGetter: intl_temporal, TemporalPlainYearMonthMonthCodeGetter: intl_temporal, TemporalPlainYearMonthEraGetter: intl_temporal,
    TemporalPlainYearMonthEraYearGetter: intl_temporal, TemporalPlainYearMonthReferenceISODayGetter: intl_temporal, TemporalPlainYearMonthDaysInMonthGetter: intl_temporal,
    TemporalPlainYearMonthDaysInYearGetter: intl_temporal, TemporalPlainYearMonthMonthsInYearGetter: intl_temporal, TemporalPlainYearMonthInLeapYearGetter: intl_temporal,
    TemporalPlainYearMonthEquals: intl_temporal, TemporalPlainYearMonthToString: intl_temporal, TemporalPlainYearMonthToJSON: intl_temporal, TemporalPlainYearMonthToLocaleString: intl_temporal,
    TemporalPlainYearMonthAdd: intl_temporal, TemporalPlainYearMonthSubtract: intl_temporal, TemporalPlainYearMonthUntil: intl_temporal, TemporalPlainYearMonthSince: intl_temporal,
    TemporalPlainYearMonthWith: intl_temporal, TemporalPlainYearMonthValueOf: intl_temporal, TemporalPlainYearMonthToPlainDate: intl_temporal, TemporalPlainDateTime: intl_temporal,
    TemporalPlainDateTimeFrom: intl_temporal, TemporalPlainDateTimeCompare: intl_temporal, TemporalPlainDateTimeAdd: intl_temporal, TemporalPlainDateTimeSubtract: intl_temporal,
    TemporalPlainDateTimeRound: intl_temporal, TemporalPlainDateTimeUntil: intl_temporal, TemporalPlainDateTimeSince: intl_temporal, TemporalPlainDateTimeToString: intl_temporal,
    TemporalPlainDateTimeToJSON: intl_temporal, TemporalPlainDateTimeToPlainDate: intl_temporal, TemporalPlainDateTimeToPlainTime: intl_temporal,
    TemporalPlainDateTimeValueOf: intl_temporal, TemporalPlainDateTimeToZonedDateTime: intl_temporal, TemporalPlainDateTimeWith: intl_temporal, TemporalPlainDateTimeWithCalendar: intl_temporal,
    TemporalPlainDateTimeWithPlainTime: intl_temporal, TemporalPlainDateTimeEquals: intl_temporal, TemporalPlainDateTimeCalendarIdGetter: intl_temporal,
    TemporalPlainDateTimeYearGetter: intl_temporal, TemporalPlainDateTimeMonthGetter: intl_temporal, TemporalPlainDateTimeMonthCodeGetter: intl_temporal,
    TemporalPlainDateTimeDayGetter: intl_temporal, TemporalPlainDateTimeEraGetter: intl_temporal, TemporalPlainDateTimeEraYearGetter: intl_temporal,
    TemporalPlainDateTimeDayOfWeekGetter: intl_temporal, TemporalPlainDateTimeDayOfYearGetter: intl_temporal, TemporalPlainDateTimeWeekOfYearGetter: intl_temporal,
    TemporalPlainDateTimeYearOfWeekGetter: intl_temporal, TemporalPlainDateTimeDaysInWeekGetter: intl_temporal, TemporalPlainDateTimeDaysInMonthGetter: intl_temporal,
    TemporalPlainDateTimeDaysInYearGetter: intl_temporal, TemporalPlainDateTimeMonthsInYearGetter: intl_temporal, TemporalPlainDateTimeInLeapYearGetter: intl_temporal,
    TemporalPlainDateTimeHourGetter: intl_temporal, TemporalPlainDateTimeMinuteGetter: intl_temporal, TemporalPlainDateTimeSecondGetter: intl_temporal,
    TemporalPlainDateTimeMillisecondGetter: intl_temporal, TemporalPlainDateTimeMicrosecondGetter: intl_temporal, TemporalPlainDateTimeNanosecondGetter: intl_temporal,
    TemporalZonedDateTime: intl_temporal, TemporalZonedDateTimeEpochNanosecondsGetter: intl_temporal, TemporalZonedDateTimeFrom: intl_temporal, TemporalZonedDateTimeCompare: intl_temporal,
    TemporalZonedDateTimeEquals: intl_temporal, TemporalZonedDateTimeWithTimeZone: intl_temporal, TemporalZonedDateTimeWith: intl_temporal, TemporalZonedDateTimeWithCalendar: intl_temporal,
    TemporalZonedDateTimeWithPlainTime: intl_temporal, TemporalZonedDateTimeToInstant: intl_temporal, TemporalZonedDateTimeToPlainDate: intl_temporal,
    TemporalZonedDateTimeToPlainDateTime: intl_temporal, TemporalZonedDateTimeToPlainTime: intl_temporal, TemporalZonedDateTimeValueOf: intl_temporal,
    TemporalZonedDateTimeAdd: intl_temporal, TemporalZonedDateTimeSubtract: intl_temporal, TemporalZonedDateTimeGetTimeZoneTransition: intl_temporal,
    TemporalZonedDateTimeStartOfDay: intl_temporal, TemporalZonedDateTimeRound: intl_temporal, TemporalZonedDateTimeUntil: intl_temporal, TemporalZonedDateTimeSince: intl_temporal,
    TemporalZonedDateTimeToString: intl_temporal, TemporalZonedDateTimeToJSON: intl_temporal, TemporalZonedDateTimeToLocaleString: intl_temporal,
    TemporalZonedDateTimeTimeZoneIdGetter: intl_temporal, TemporalZonedDateTimeCalendarIdGetter: intl_temporal, TemporalZonedDateTimeYearGetter: intl_temporal,
    TemporalZonedDateTimeMonthGetter: intl_temporal, TemporalZonedDateTimeMonthCodeGetter: intl_temporal, TemporalZonedDateTimeDayGetter: intl_temporal,
    TemporalZonedDateTimeHourGetter: intl_temporal, TemporalZonedDateTimeMinuteGetter: intl_temporal, TemporalZonedDateTimeSecondGetter: intl_temporal,
    TemporalZonedDateTimeMillisecondGetter: intl_temporal, TemporalZonedDateTimeMicrosecondGetter: intl_temporal, TemporalZonedDateTimeNanosecondGetter: intl_temporal,
    TemporalZonedDateTimeEraGetter: intl_temporal, TemporalZonedDateTimeEraYearGetter: intl_temporal, TemporalZonedDateTimeDayOfWeekGetter: intl_temporal,
    TemporalZonedDateTimeDayOfYearGetter: intl_temporal, TemporalZonedDateTimeWeekOfYearGetter: intl_temporal, TemporalZonedDateTimeYearOfWeekGetter: intl_temporal,
    TemporalZonedDateTimeDaysInWeekGetter: intl_temporal, TemporalZonedDateTimeDaysInMonthGetter: intl_temporal, TemporalZonedDateTimeDaysInYearGetter: intl_temporal,
    TemporalZonedDateTimeMonthsInYearGetter: intl_temporal, TemporalZonedDateTimeInLeapYearGetter: intl_temporal, TemporalZonedDateTimeEpochMillisecondsGetter: intl_temporal,
    TemporalZonedDateTimeHoursInDayGetter: intl_temporal, TemporalZonedDateTimeOffsetGetter: intl_temporal, TemporalZonedDateTimeOffsetNanosecondsGetter: intl_temporal,
    TemporalInstant: intl_temporal, TemporalInstantFrom: intl_temporal, TemporalInstantCompare: intl_temporal, TemporalInstantFromEpochMilliseconds: intl_temporal,
    TemporalInstantFromEpochNanoseconds: intl_temporal, TemporalInstantEpochNanosecondsGetter: intl_temporal, TemporalInstantEpochMillisecondsGetter: intl_temporal,
    TemporalInstantToString: intl_temporal, TemporalInstantToJSON: intl_temporal, TemporalInstantValueOf: intl_temporal, TemporalInstantEquals: intl_temporal, TemporalInstantAdd: intl_temporal,
    TemporalInstantSubtract: intl_temporal, TemporalInstantRound: intl_temporal, TemporalInstantSince: intl_temporal, TemporalInstantUntil: intl_temporal, TemporalInstantToZonedDateTimeISO: intl_temporal,
    TemporalNowInstant: intl_temporal, TemporalNowPlainDateISO: intl_temporal, TemporalNowPlainDateTimeISO: intl_temporal, TemporalNowPlainTimeISO: intl_temporal,
    TemporalNowTimeZoneId: intl_temporal, TemporalNowZonedDateTimeISO: intl_temporal, MathLog, MathPow, MathFloor, MathMin, MathMax,
    MathRandom, MathAbs, MathCeil, MathRound, MathTrunc, MathSqrt, MathSign, MathAcos, MathAsin, MathAtan,
    MathCos, MathExp, MathSin, MathTan, MathAtan2, NumberString, NumberToLocaleString, Number, NumberValueOf,
    MathAcosh, MathAsinh, MathAtanh, MathCbrt, MathCosh, MathExpm1, MathFround, MathHypot, MathImul,
    MathLog10, MathLog1p, MathLog2, MathSinh, MathTanh, MathClz32, MathF16Round, MathSumPrecise, NumberIsNaN,
    NumberIsFinite, NumberIsInteger, NumberIsSafeInteger, NumberParseFloat, GlobalIsNaN, GlobalIsFinite,
    NumberFixed, NumberExponential, NumberPrecision, Promise, PromiseSpeciesGetter, PromiseResolve, PromiseReject,
    PromiseTry, PromiseWithResolvers, PromiseCapabilityExecutor, PromiseThen, PromiseCatch, PromiseFinally,
    PromiseFinallyHandler, PromiseFinallyContinuationHandler, PromiseAll, PromiseAllKeyed, PromiseRace,
    PromiseAllSettled, PromiseAllSettledKeyed, PromiseAny, PromiseAggregateJob, AsyncFromSyncValue, AsyncFromSyncValueRejected,
    AsyncGeneratorDelegateFulfilled, AsyncGeneratorDelegateRejected, WithEnter, WithExit, WasmHost: unshared,
    WebAssemblyValidate, WebAssemblyCompile, WebAssemblyInstantiate, WasmModule, WasmModuleExports, WasmModuleImports,
    WasmModuleCustomSections, WasmInstance, WasmInstanceExportsGetter, WasmMemory, WasmMemoryGrow, WasmMemoryBufferGetter,
    WasmTable, WasmTableLengthGetter, WasmTableGrow, WasmTableGet, WasmTableSet, WasmGlobal, WasmGlobalValueGetter,
    WasmGlobalValueSetter, WasmGlobalValueOf, WasmTag, WasmCompileError, WasmLinkError, WasmRuntimeError,
    /// A Wasm function as JavaScript sees it; its environment is the Wasm closure.
    WasmExportedFunction: unshared, HostFunction: unshared, CallSiteConstructor, CallSiteGetFunction,
    MathInitialize: unshared,
    /// Initializers of the lazily installed namespaces and groups (`install_lazy_builtin_namespace`).
    AtomicsInitialize: unshared, WebAssemblyInitialize: unshared, IntlInitialize: unshared, ReflectInitialize: unshared,
    JsonInitialize: unshared,
    ProxyInitialize: unshared, LazyConstructorInitialize: unshared, FinalizationRegistryInitialize: unshared,
    DataViewInitialize: unshared, DateInitialize: unshared,
    /// The typed array kind its first argument names, but Uint8Array (`install_lazy_typed_array_kinds`).
    TypedArrayKindInitialize: unshared,
    /// The legacy statics of a `RegExp` constructor (`install_regexp_legacy_accessors`).
    RegExpLegacyInitialize: unshared,
    /// The `console` family's stderr writer (`warn`/`error`).
    PrintError,
}
