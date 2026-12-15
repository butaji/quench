//! The builtin function kinds: one `Native` per builtin, in discriminant order.

/// Declares `Native`, one entry per builtin function kind, in discriminant order. The order fixes
/// the discriminants that tables index and snapshots serialize, so entries never move. An entry
/// marked `: unshared` is not a shared function object: `Vm::native_value` never builds it.
/// `Native::COUNT` (`heap/cell/snapshot.rs`) is the list's length: `ALL`'s type states it, so a
/// list of another length does not compile.
macro_rules! natives {
    ($( $(#[$meta:meta])* $variant:ident $(: $flag:ident)? ),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u16)]
        pub enum Native {
            $( $(#[$meta])* $variant, )*
        }

        impl Native {
            /// Every native in discriminant order: `ALL[n as usize]` has discriminant `n`.
            pub const ALL: [Native; Native::COUNT as usize] = [$(Native::$variant),*];

            /// The native whose code is `code`, the `u16` a function record keeps it as; `None` for a
            /// code no native takes.
            #[inline]
            pub fn from_code(code: u16) -> Option<Self> {
                Self::ALL.get(usize::from(code)).copied()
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
                /// Each native's `unshared` flag, by discriminant.
                const UNSHARED: [bool; Native::COUNT as usize] = [$(natives!(@unshared $($flag)?)),*];
                !UNSHARED[self as usize]
            }
        }
    };
    (@unshared) => { false };
    (@unshared unshared) => { true };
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
    ReflectConstruct, Proxy, ProxyRevocable, ProxyRevoke, LazyDataProperty: unshared, TemporalInitialize: unshared,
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
    AsyncIteratorDispose, AsyncIteratorDisposeFulfilled, Test262Agent, WeakMap, WeakMapGet, WeakMapSet,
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
    BigIntAsUintN, IntlNumberFormat, IntlNumberFormatSupportedLocalesOf, IntlNumberFormatFormatGetter,
    IntlNumberFormatFormat, IntlNumberFormatFormatToParts, IntlNumberFormatFormatRange, IntlNumberFormatFormatRangeToParts,
    IntlNumberFormatResolvedOptions, IntlGetCanonicalLocales, IntlSupportedValuesOf, IntlLocale, IntlLocaleToString,
    IntlLocaleMaximize, IntlLocaleMinimize, IntlLocaleGetCalendars, IntlLocaleGetCollations, IntlLocaleGetHourCycles,
    IntlLocaleGetNumberingSystems, IntlLocaleGetTimeZones, IntlLocaleGetTextInfo, IntlLocaleGetWeekInfo,
    IntlLocaleBaseNameGetter, IntlLocaleLanguageGetter, IntlLocaleScriptGetter, IntlLocaleRegionGetter,
    IntlLocaleVariantsGetter, IntlLocaleCalendarGetter, IntlLocaleCollationGetter, IntlLocaleHourCycleGetter,
    IntlLocaleCaseFirstGetter, IntlLocaleFirstDayOfWeekGetter, IntlLocaleNumberingSystemGetter, IntlLocaleNumericGetter,
    IntlCollator, IntlCollatorSupportedLocalesOf, IntlCollatorCompareGetter, IntlCollatorCompare, IntlCollatorResolvedOptions,
    IntlPluralRules, IntlPluralRulesSupportedLocalesOf, IntlPluralRulesSelect, IntlPluralRulesSelectRange,
    IntlPluralRulesResolvedOptions, IntlDateTimeFormat, IntlDateTimeFormatFormatGetter, IntlDateTimeFormatFormat,
    IntlDateTimeFormatFormatToParts, IntlDateTimeFormatFormatRange, IntlDateTimeFormatFormatRangeToParts,
    IntlDateTimeFormatSupportedLocalesOf, IntlDateTimeFormatResolvedOptions, IntlDisplayNames, IntlDisplayNamesOf,
    IntlDisplayNamesResolvedOptions, IntlDisplayNamesSupportedLocalesOf, IntlDurationFormat, IntlDurationFormatFormatGetter,
    IntlDurationFormatFormat, IntlDurationFormatFormatToParts, IntlDurationFormatResolvedOptions, IntlDurationFormatSupportedLocalesOf,
    IntlListFormat, IntlListFormatFormatGetter, IntlListFormatFormat, IntlListFormatFormatToParts, IntlListFormatResolvedOptions,
    IntlListFormatSupportedLocalesOf, IntlRelativeTimeFormat, IntlRelativeTimeFormatSupportedLocalesOf,
    IntlRelativeTimeFormatFormat, IntlRelativeTimeFormatFormatToParts, IntlRelativeTimeFormatResolvedOptions,
    IntlSegmenter, IntlSegmenterSupportedLocalesOf, IntlSegmenterSegment, IntlSegmenterResolvedOptions,
    IntlSegmenterSegmentsIterator, IntlSegmenterSegmentsContaining, IntlSegmenterIteratorNext, SymbolFor,
    SymbolKeyFor, StringCharCodeAt, StringSlice, StringCharAt, StringSubstring, StringSubstr, StringIncludes,
    StringStartsWith, StringEndsWith, StringIndexOf, StringLastIndexOf, StringToString, StringValueOf,
    StringLocaleCompare, StringToLocaleLowerCase, StringToLocaleUpperCase, StringReplace, StringSplit,
    StringTrim, StringTrimStart, StringTrimEnd, StringRepeat, StringPadStart, StringPadEnd, StringMatch,
    StringMatchAll, StringSearch, StringReplaceAll, StringAt, StringCodePointAt, StringToUpperCase, StringToLowerCase,
    StringConcat, StringNormalize, StringValues, StringAnchor, StringBig, StringBlink, StringBold, StringFixed,
    StringFontcolor, StringFontsize, StringItalics, StringLink, StringSmall, StringStrike, StringSub,
    StringSup, EncodeUri, EncodeUriComponent, DecodeUri, DecodeUriComponent, GlobalEscape, GlobalUnescape,
    StringFromCharCode, StringFromCodePoint, StringRaw, StringIsWellFormed, StringToWellFormed, ParseInt,
    TemporalToLocaleString, TemporalDuration, TemporalDurationFrom, TemporalDurationCompare, TemporalDurationAdd,
    TemporalDurationSubtract, TemporalDurationWith, TemporalDurationAbs, TemporalDurationNegated, TemporalDurationTotal,
    TemporalDurationRound, TemporalDurationToString, TemporalDurationToJSON, TemporalDurationValueOf,
    TemporalDurationYearsGetter, TemporalDurationMonthsGetter, TemporalDurationWeeksGetter, TemporalDurationDaysGetter,
    TemporalDurationHoursGetter, TemporalDurationMinutesGetter, TemporalDurationSecondsGetter, TemporalDurationMillisecondsGetter,
    TemporalDurationMicrosecondsGetter, TemporalDurationNanosecondsGetter, TemporalDurationSignGetter,
    TemporalDurationBlankGetter, TemporalPlainDate, TemporalPlainDateFrom, TemporalPlainDateCompare,
    TemporalPlainDateCalendarIdGetter, TemporalPlainDateYearGetter, TemporalPlainDateMonthGetter, TemporalPlainDateMonthCodeGetter,
    TemporalPlainDateDayGetter, TemporalPlainDateEraGetter, TemporalPlainDateEraYearGetter, TemporalPlainDateDayOfWeekGetter,
    TemporalPlainDateDayOfYearGetter, TemporalPlainDateWeekOfYearGetter, TemporalPlainDateYearOfWeekGetter,
    TemporalPlainDateDaysInWeekGetter, TemporalPlainDateDaysInMonthGetter, TemporalPlainDateDaysInYearGetter,
    TemporalPlainDateMonthsInYearGetter, TemporalPlainDateInLeapYearGetter, TemporalPlainDateToString,
    TemporalPlainDateToJSON, TemporalPlainDateToLocaleString, TemporalPlainDateToPlainDateTime, TemporalPlainDateToPlainMonthDay,
    TemporalPlainDateToPlainYearMonth, TemporalPlainDateToZonedDateTime, TemporalPlainDateEquals, TemporalPlainDateWith,
    TemporalPlainDateValueOf, TemporalPlainDateWithCalendar, TemporalPlainDateAdd, TemporalPlainDateSubtract,
    TemporalPlainDateUntil, TemporalPlainDateSince, TemporalPlainTime, TemporalPlainTimeFrom, TemporalPlainTimeCompare,
    TemporalPlainTimeAdd, TemporalPlainTimeSubtract, TemporalPlainTimeEquals, TemporalPlainTimeHourGetter,
    TemporalPlainTimeMinuteGetter, TemporalPlainTimeSecondGetter, TemporalPlainTimeMillisecondGetter,
    TemporalPlainTimeMicrosecondGetter, TemporalPlainTimeNanosecondGetter, TemporalPlainTimeValueOf,
    TemporalPlainTimeRound, TemporalPlainTimeUntil, TemporalPlainTimeSince, TemporalPlainTimeToString,
    TemporalPlainTimeToJSON, TemporalPlainTimeWith, TemporalPlainMonthDay, TemporalPlainMonthDayFrom,
    TemporalPlainMonthDayCompare, TemporalPlainMonthDayCalendarIdGetter, TemporalPlainMonthDayDayGetter,
    TemporalPlainMonthDayMonthCodeGetter, TemporalPlainMonthDayEquals, TemporalPlainMonthDayToString,
    TemporalPlainMonthDayToJSON, TemporalPlainMonthDayToLocaleString, TemporalPlainMonthDayToPlainDate,
    TemporalPlainMonthDayWith, TemporalPlainMonthDayValueOf, TemporalPlainYearMonth, TemporalPlainYearMonthFrom,
    TemporalPlainYearMonthCompare, TemporalPlainYearMonthCalendarIdGetter, TemporalPlainYearMonthYearGetter,
    TemporalPlainYearMonthMonthGetter, TemporalPlainYearMonthMonthCodeGetter, TemporalPlainYearMonthEraGetter,
    TemporalPlainYearMonthEraYearGetter, TemporalPlainYearMonthReferenceISODayGetter, TemporalPlainYearMonthDaysInMonthGetter,
    TemporalPlainYearMonthDaysInYearGetter, TemporalPlainYearMonthMonthsInYearGetter, TemporalPlainYearMonthInLeapYearGetter,
    TemporalPlainYearMonthEquals, TemporalPlainYearMonthToString, TemporalPlainYearMonthToJSON, TemporalPlainYearMonthToLocaleString,
    TemporalPlainYearMonthAdd, TemporalPlainYearMonthSubtract, TemporalPlainYearMonthUntil, TemporalPlainYearMonthSince,
    TemporalPlainYearMonthWith, TemporalPlainYearMonthValueOf, TemporalPlainYearMonthToPlainDate, TemporalPlainDateTime,
    TemporalPlainDateTimeFrom, TemporalPlainDateTimeCompare, TemporalPlainDateTimeAdd, TemporalPlainDateTimeSubtract,
    TemporalPlainDateTimeRound, TemporalPlainDateTimeUntil, TemporalPlainDateTimeSince, TemporalPlainDateTimeToString,
    TemporalPlainDateTimeToJSON, TemporalPlainDateTimeToPlainDate, TemporalPlainDateTimeToPlainTime,
    TemporalPlainDateTimeValueOf, TemporalPlainDateTimeToZonedDateTime, TemporalPlainDateTimeWith, TemporalPlainDateTimeWithCalendar,
    TemporalPlainDateTimeWithPlainTime, TemporalPlainDateTimeEquals, TemporalPlainDateTimeCalendarIdGetter,
    TemporalPlainDateTimeYearGetter, TemporalPlainDateTimeMonthGetter, TemporalPlainDateTimeMonthCodeGetter,
    TemporalPlainDateTimeDayGetter, TemporalPlainDateTimeEraGetter, TemporalPlainDateTimeEraYearGetter,
    TemporalPlainDateTimeDayOfWeekGetter, TemporalPlainDateTimeDayOfYearGetter, TemporalPlainDateTimeWeekOfYearGetter,
    TemporalPlainDateTimeYearOfWeekGetter, TemporalPlainDateTimeDaysInWeekGetter, TemporalPlainDateTimeDaysInMonthGetter,
    TemporalPlainDateTimeDaysInYearGetter, TemporalPlainDateTimeMonthsInYearGetter, TemporalPlainDateTimeInLeapYearGetter,
    TemporalPlainDateTimeHourGetter, TemporalPlainDateTimeMinuteGetter, TemporalPlainDateTimeSecondGetter,
    TemporalPlainDateTimeMillisecondGetter, TemporalPlainDateTimeMicrosecondGetter, TemporalPlainDateTimeNanosecondGetter,
    TemporalZonedDateTime, TemporalZonedDateTimeEpochNanosecondsGetter, TemporalZonedDateTimeFrom, TemporalZonedDateTimeCompare,
    TemporalZonedDateTimeEquals, TemporalZonedDateTimeWithTimeZone, TemporalZonedDateTimeWith, TemporalZonedDateTimeWithCalendar,
    TemporalZonedDateTimeWithPlainTime, TemporalZonedDateTimeToInstant, TemporalZonedDateTimeToPlainDate,
    TemporalZonedDateTimeToPlainDateTime, TemporalZonedDateTimeToPlainTime, TemporalZonedDateTimeValueOf,
    TemporalZonedDateTimeAdd, TemporalZonedDateTimeSubtract, TemporalZonedDateTimeGetTimeZoneTransition,
    TemporalZonedDateTimeStartOfDay, TemporalZonedDateTimeRound, TemporalZonedDateTimeUntil, TemporalZonedDateTimeSince,
    TemporalZonedDateTimeToString, TemporalZonedDateTimeToJSON, TemporalZonedDateTimeToLocaleString,
    TemporalZonedDateTimeTimeZoneIdGetter, TemporalZonedDateTimeCalendarIdGetter, TemporalZonedDateTimeYearGetter,
    TemporalZonedDateTimeMonthGetter, TemporalZonedDateTimeMonthCodeGetter, TemporalZonedDateTimeDayGetter,
    TemporalZonedDateTimeHourGetter, TemporalZonedDateTimeMinuteGetter, TemporalZonedDateTimeSecondGetter,
    TemporalZonedDateTimeMillisecondGetter, TemporalZonedDateTimeMicrosecondGetter, TemporalZonedDateTimeNanosecondGetter,
    TemporalZonedDateTimeEraGetter, TemporalZonedDateTimeEraYearGetter, TemporalZonedDateTimeDayOfWeekGetter,
    TemporalZonedDateTimeDayOfYearGetter, TemporalZonedDateTimeWeekOfYearGetter, TemporalZonedDateTimeYearOfWeekGetter,
    TemporalZonedDateTimeDaysInWeekGetter, TemporalZonedDateTimeDaysInMonthGetter, TemporalZonedDateTimeDaysInYearGetter,
    TemporalZonedDateTimeMonthsInYearGetter, TemporalZonedDateTimeInLeapYearGetter, TemporalZonedDateTimeEpochMillisecondsGetter,
    TemporalZonedDateTimeHoursInDayGetter, TemporalZonedDateTimeOffsetGetter, TemporalZonedDateTimeOffsetNanosecondsGetter,
    TemporalInstant, TemporalInstantFrom, TemporalInstantCompare, TemporalInstantFromEpochMilliseconds,
    TemporalInstantFromEpochNanoseconds, TemporalInstantEpochNanosecondsGetter, TemporalInstantEpochMillisecondsGetter,
    TemporalInstantToString, TemporalInstantToJSON, TemporalInstantValueOf, TemporalInstantEquals, TemporalInstantAdd,
    TemporalInstantSubtract, TemporalInstantRound, TemporalInstantSince, TemporalInstantUntil, TemporalInstantToZonedDateTimeISO,
    TemporalNowInstant, TemporalNowPlainDateISO, TemporalNowPlainDateTimeISO, TemporalNowPlainTimeISO,
    TemporalNowTimeZoneId, TemporalNowZonedDateTimeISO, MathLog, MathPow, MathFloor, MathMin, MathMax,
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
    ProxyInitialize: unshared, WeakRefInitialize: unshared, FinalizationRegistryInitialize: unshared,
    DataViewInitialize: unshared,
    /// The `console` family's stderr writer (`warn`/`error`).
    PrintError,
}
