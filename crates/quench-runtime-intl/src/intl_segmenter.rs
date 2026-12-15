use crate::intl_display_names::ALPHA2_LENGTH;
use crate::intl_prelude::*;
use crate::option_read::get_option;
use quench_intl::LocaleMatcher;
use quench_temporal::{OptionEnum, option_enum};
use unicode_segmentation::UnicodeSegmentation;

option_enum! {
    /// The text unit a segmenter splits its input into.
    pub(crate) enum SegmenterGranularity {
        Grapheme = ["grapheme"],
        Word = ["word"],
        Sentence = ["sentence"],
    }
}

const SEGMENTER_LOCALE_SLOT: &str = "\0quench:intl-segmenter-locale";
const SEGMENTER_GRANULARITY_SLOT: &str = "\0quench:intl-segmenter-granularity";
const SEGMENTS_DATA_SLOT: &str = "\0quench:intl-segments-data";

#[quench_macros::ext(IntlSegmenterVm)]
impl Vm {
    pub(super) fn install_intl_segmenter_for_realm(
        &mut self,
        intl: Value,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let constructor = self.native_with_realm(Native::IntlSegmenter, global, global);
        self.set_builtin_function_name(constructor, "Segmenter")?;
        let prototype = self.allocate_object(Self::empty_object(object_prototype));
        self.realm
            .intrinsics
            .set_intl(global, IntlIntrinsic::SegmenterPrototype, prototype);
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        self.set_non_writable_property(constructor, "prototype");
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.install_builtin_to_string_tag(prototype, "Intl.Segmenter")?;
        for (name, native) in [
            ("segment", Native::IntlSegmenterSegment),
            ("resolvedOptions", Native::IntlSegmenterResolvedOptions),
        ] {
            let method = self.native_with_realm(native, global, global);
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        let segments_prototype = self.install_segments_prototype(global, object_prototype)?;
        let containing =
            self.native_with_realm(Native::IntlSegmenterSegmentsContaining, global, global);
        self.set_builtin_function_name(containing, "containing")?;
        self.set_builtin_value_named(segments_prototype, "containing", containing)?;
        let supported =
            self.native_with_realm(Native::IntlSegmenterSupportedLocalesOf, global, global);
        self.set_builtin_function_name(supported, "supportedLocalesOf")?;
        self.set_builtin_value_named(constructor, "supportedLocalesOf", supported)?;
        self.set_builtin_value_named(intl, "Segmenter", constructor)
    }

    fn install_segments_prototype(
        &mut self,
        global: Value,
        object_prototype: Value,
    ) -> Result<Value, JsError> {
        let segments_prototype = self.allocate_object(Self::empty_object(object_prototype));
        self.realm.intrinsics.set_intl(
            global,
            IntlIntrinsic::SegmentsPrototype,
            segments_prototype,
        );
        let iterator_prototype =
            self.realm.intrinsics.builtin_prototypes[&(global, Native::Iterator)];
        let iterator_prototype = self.allocate_object(Self::empty_object(iterator_prototype));
        self.realm.intrinsics.set_intl(
            global,
            IntlIntrinsic::SegmentIteratorPrototype,
            iterator_prototype,
        );
        self.install_builtin_to_string_tag(iterator_prototype, "Segmenter String Iterator")?;
        let next = self.native_with_realm(Native::IntlSegmenterIteratorNext, global, global);
        self.set_builtin_function_name(next, "next")?;
        self.set_builtin_value_named(iterator_prototype, "next", next)?;
        let iterator =
            self.native_with_realm(Native::IntlSegmenterSegmentsIterator, global, global);
        self.set_builtin_function_name(iterator, "[Symbol.iterator]")?;
        let symbol_iterator = self.well_known_symbols[WellKnownSymbol::Iterator];
        self.set_symbol_property(segments_prototype, symbol_iterator, iterator)?;
        Ok(segments_prototype)
    }

    pub(super) fn intl_segmenter_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied().chain([new_target]), |vm| {
            let prototype = vm.intl_instance_prototype(p, new_target, Native::IntlSegmenter)?;
            vm.with_call_roots([prototype], |vm| {
                let locale = vm
                    .canonical_locale_list(p, args.first().copied())?
                    .into_iter()
                    .find(|locale| segmenter_locale_supported(locale))
                    .unwrap_or_else(|| "en-US".into());
                let granularity = vm.segmenter_granularity(p, args.get(1).copied())?;

                let segmenter = vm.allocate_object(Self::empty_object(prototype));
                vm.set_hidden_string(segmenter, SEGMENTER_LOCALE_SLOT, &locale)?;
                vm.set_hidden_string(segmenter, SEGMENTER_GRANULARITY_SLOT, granularity.name())?;
                Ok(segmenter)
            })
        })
    }

    fn segmenter_resolved_options(
        &mut self,
        locale: &str,
        granularity: SegmenterGranularity,
    ) -> Result<Value, JsError> {
        let result = self.allocate_object(Self::empty_object(
            self.realm_object_prototype(self.realm.globals),
        ));
        self.set_intl_string_property(result, "locale", locale)?;
        self.set_intl_string_property(result, "granularity", granularity.name())?;
        Ok(result)
    }

    fn segmenter_granularity(
        &mut self,
        p: &ResidualProgram,
        options: Option<Value>,
    ) -> Result<SegmenterGranularity, JsError> {
        let options = self.get_options_object(p, options)?;
        get_option::<LocaleMatcher>(self, p, options, "localeMatcher")?;
        Ok(get_option::<SegmenterGranularity>(self, p, options, "granularity")?
            .unwrap_or(SegmenterGranularity::Grapheme))
    }

    /// Intl.Segmenter.prototype.segment: the segments of the value, under the receiver's
    /// granularity.
    pub(super) fn intl_segmenter_segment(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (_, granularity) = self.segmenter_slots(p, this)?;
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        self.create_segments(p, this, value, granularity)
    }

    pub(super) fn intl_segmenter_resolved_options(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (locale, granularity) = self.segmenter_slots(p, this)?;
        self.segmenter_resolved_options(&locale, granularity)
    }

    /// The locale and granularity a Segmenter receiver holds.
    fn segmenter_slots(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<(String, SegmenterGranularity), JsError> {
        let locale = self
            .hidden_string(this, SEGMENTER_LOCALE_SLOT)
            .ok_or_else(|| self.type_error(p, "incompatible Segmenter receiver".into()))?;
        let granularity = self
            .hidden_string(this, SEGMENTER_GRANULARITY_SLOT)
            .and_then(|text| SegmenterGranularity::from_spelling(&text))
            .unwrap_or(SegmenterGranularity::Grapheme);
        Ok((locale, granularity))
    }

    fn create_segments(
        &mut self,
        p: &ResidualProgram,
        segmenter: Value,
        value: Value,
        granularity: SegmenterGranularity,
    ) -> Result<Value, JsError> {
        self.with_call_roots([segmenter, value], |vm| {
            let input = vm.coerce_js_string(p, value)?;
            let boundaries = segmenter_boundaries(input.host_string(), granularity)
                .into_iter()
                .map(|index| Value::number(index as f64))
                .collect();
            let boundaries = vm.new_array(boundaries);
            let input = vm.allocate_string(input);
            let prototype = vm.realm.intrinsics.intl_required(
                vm.realm.globals,
                IntlIntrinsic::SegmentsPrototype,
                "Intl.Segments prototype",
            )?;
            let object = vm.allocate_object(Self::empty_object(prototype));
            let data = vm.new_array(vec![segmenter, input, boundaries]);
            vm.set_hidden_value(object, SEGMENTS_DATA_SLOT, data)?;
            Ok(object)
        })
    }

    /// Segments.prototype[Symbol.iterator]: a cursor over the segments.
    pub(super) fn intl_segments_iterator(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let data = self.segments_data(p, this)?;
        self.with_call_roots([this, data], |vm| {
            let prototype = vm.realm.intrinsics.intl_required(
                vm.realm.globals,
                IntlIntrinsic::SegmentIteratorPrototype,
                "Intl.SegmentIterator prototype",
            )?;
            Ok(vm.allocate_iterator(IteratorRecord::new(
                Self::empty_object(prototype),
                data,
                IteratorKind::IntlSegments.code(),
                quench_runtime::library_surface::IteratorExt::default(),
            )))
        })
    }

    /// Segments.prototype.containing: the segment that holds the index, or undefined.
    pub(super) fn intl_segments_containing(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let data = self.segments_data(p, this)?;
        self.with_call_roots([this, data].into_iter().chain(args.iter().copied()), |vm| {
            let index = vm.to_number(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
            let index = if index.is_nan() { 0.0 } else { index.trunc() };
            if !index.is_finite() || index < 0.0 {
                return Ok(Value::UNDEFINED);
            }
            Ok(vm
                .segment_data(p, data, index as usize)?
                .map_or(Value::UNDEFINED, |(value, _)| value))
        })
    }

    fn segments_data(&mut self, p: &ResidualProgram, this: Value) -> Result<Value, JsError> {
        self.hidden_value(this, SEGMENTS_DATA_SLOT)
            .ok_or_else(|| self.type_error(p, "incompatible Segments receiver".into()))
    }

    fn segment_tuple(
        &mut self,
        p: &ResidualProgram,
        data: Value,
    ) -> Result<(Value, Value, Value), JsError> {
        // The private state tuple owns [segmenter, input, boundaries]; public
        // Segments and cursors share it without retaining one another.
        let Some(held_values) = self.heap_reads().array_values(data) else {
            return Err(self.type_error(p, "incompatible Segments receiver".into()));
        };
        let [segmenter, input, boundaries] = held_values.as_slice() else {
            return Err(self.type_error(p, "incompatible Segments receiver".into()));
        };
        Ok((*segmenter, *input, *boundaries))
    }

    fn segment_text_span(
        &mut self,
        input: Value,
        boundaries: Value,
        index: usize,
    ) -> Option<(JsString, usize, usize)> {
        let text = self.heap_reads().string(input)?;
        if index >= text.units().len() {
            return None;
        }
        let boundary_values = self.heap_reads().array_values_cow(boundaries)?;
        let end = boundary_values
            .partition_point(|boundary| boundary.as_number().unwrap_or(0.0) <= index as f64);
        let (start, end) = end
            .checked_sub(1)
            .and_then(|start| boundary_values.get(start).zip(boundary_values.get(end)))?;
        let start = start.as_number().unwrap_or(0.0) as usize;
        let end = end.as_number().unwrap_or(0.0) as usize;
        let units = text.units().get_range(start..end)?;
        Some((JsString::from_unit_run(units), start, end))
    }

    fn segment_data(
        &mut self,
        p: &ResidualProgram,
        data: Value,
        index: usize,
    ) -> Result<Option<(Value, usize)>, JsError> {
        let (segmenter, input, boundaries) = self.segment_tuple(p, data)?;
        let Some((text, start, end)) = self.segment_text_span(input, boundaries, index) else {
            return Ok(None);
        };
        let word = self
            .hidden_string(segmenter, SEGMENTER_GRANULARITY_SLOT)
            .as_deref()
            == Some("word");
        let word_like = text.host_string().chars().any(char::is_alphanumeric);
        let object = self.allocate_object(Self::empty_object(
            self.realm_object_prototype(self.realm.globals),
        ));
        let text = self.allocate_string(text);
        self.set_named(p, object, "segment", text)?;
        self.set_named(p, object, "index", Value::number(start as f64))?;
        self.set_named(p, object, "input", input)?;
        if word {
            self.set_named(
                p,
                object,
                "isWordLike",
                if word_like { Value::TRUE } else { Value::FALSE },
            )?;
        }
        Ok(Some((object, end)))
    }

    pub(super) fn intl_segment_iterator_next(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots([iterator], |vm| {
            let (data, index, done) = match vm.heap_reads().iterator(iterator) {
                Some(record) if record.kind() == IteratorKind::IntlSegments => (
                    record.source,
                    record.ext.position(record.index),
                    record.is_done(),
                ),
                _ => return Err(vm.type_error(p, "incompatible Segment Iterator receiver".into())),
            };
            if done {
                return vm.iterator_result(Value::UNDEFINED, true);
            }
            match vm.segment_data(p, data, index)? {
                Some((value, end)) => {
                    if let Some(IteratorRecord { index, ext, .. }) = vm.iterator_mut(iterator) {
                        ext.store_position(index, end);
                    }
                    vm.iterator_result(value, false)
                }
                None => {
                    if let Some(record) = vm.iterator_mut(iterator) {
                        record.set_done(true);
                    }
                    vm.iterator_result(Value::UNDEFINED, true)
                }
            }
        })
    }
}

pub(super) fn segmenter_locale_supported(locale: &str) -> bool {
    let language = locale.split('-').next().unwrap_or_default();
    language.len() == ALPHA2_LENGTH && !language.eq_ignore_ascii_case("zz")
}

fn segmenter_boundaries(input: &str, granularity: SegmenterGranularity) -> Vec<usize> {
    let boundaries = match granularity {
        SegmenterGranularity::Sentence => sentence_boundaries(input),
        SegmenterGranularity::Word => word_boundaries(input),
        SegmenterGranularity::Grapheme => input
            .grapheme_indices(true)
            .map(|(index, _)| index)
            .chain(std::iter::once(input.len()))
            .collect(),
    };
    let mut previous = 0;
    let mut units = 0;
    boundaries
        .into_iter()
        .map(|index| {
            units += input[previous..index].encode_utf16().count();
            previous = index;
            units
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WordBoundaryKind {
    Word,
    Whitespace,
    Punctuation,
}

fn word_boundaries(input: &str) -> Vec<usize> {
    let mut result = vec![0];
    let mut kind = None;
    for (index, grapheme) in input.grapheme_indices(true) {
        let character = grapheme.chars().next().unwrap_or(' ');
        let next = if decimal_point(input, index, character) || character.is_alphanumeric() {
            WordBoundaryKind::Word
        } else if character.is_whitespace() {
            WordBoundaryKind::Whitespace
        } else {
            WordBoundaryKind::Punctuation
        };
        if kind.is_some_and(|previous| previous != next || next == WordBoundaryKind::Punctuation)
            && index > *result.last().unwrap_or(&0)
        {
            result.push(index);
        }
        kind = Some(next);
    }
    if *result.last().unwrap_or(&0) != input.len() {
        result.push(input.len());
    }
    result
}

fn decimal_point(input: &str, index: usize, character: char) -> bool {
    character == '.'
        && input[..index]
            .chars()
            .next_back()
            .is_some_and(|value| value.is_ascii_digit())
        && input[index + character.len_utf8()..]
            .chars()
            .next()
            .is_some_and(|value| value.is_ascii_digit())
}

fn sentence_boundaries(input: &str) -> Vec<usize> {
    let mut result = vec![0];
    for (index, character) in input.char_indices() {
        if matches!(character, '.' | '!' | '?') {
            let after = index + character.len_utf8();
            let end = input[after..]
                .char_indices()
                .find(|(_, ch)| !ch.is_whitespace())
                .map_or(input.len(), |(offset, _)| after + offset);
            if end > *result.last().unwrap_or(&0) && end < input.len() {
                result.push(end);
            }
        }
    }
    if *result.last().unwrap_or(&0) != input.len() {
        result.push(input.len());
    }
    result
}
