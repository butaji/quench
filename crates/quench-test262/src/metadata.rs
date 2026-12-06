//! Test262 frontmatter parsing: the dispatch metadata one test declares.

use super::TestVariant;

/// Runner metadata needed before dispatching one test.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TestMetadata {
    /// Whether the test must execute as an ES module.
    pub is_module: bool,
    /// Whether the test uses the asynchronous `$DONE` completion protocol.
    pub is_async: bool,
    /// Whether the test must run without default or declared harness sources.
    pub is_raw: bool,
    /// Whether the runner must prepend a strict directive.
    pub only_strict: bool,
    /// A script explicitly excluded from the strict variant.
    pub no_strict: bool,
    /// Harness files requested by the test, in declaration order.
    pub includes: Vec<String>,
    /// Expected early/runtime error phase, when the test is negative.
    pub negative_phase: Option<String>,
    /// Expected error constructor name, when the test is negative.
    pub negative_type: Option<String>,
    /// Whether the host permits the main agent to block in Atomics.wait.
    pub can_block: bool,
    /// Feature gates declared by the test frontmatter.
    pub features: Vec<String>,
}

#[derive(Clone, Copy)]
enum MetadataList {
    Flags,
    Includes,
    Features,
}

/// The frontmatter keys that open a list, with the list they fill.
const LIST_KEYS: [(&str, MetadataList); 3] = [
    ("flags:", MetadataList::Flags),
    ("includes:", MetadataList::Includes),
    ("features:", MetadataList::Features),
];

impl TestMetadata {
    pub fn variants(&self) -> Vec<TestVariant> {
        if self.is_module {
            vec![TestVariant::Module]
        } else if self.is_raw {
            vec![TestVariant::Raw]
        } else if self.only_strict {
            vec![TestVariant::Strict]
        } else if self.no_strict {
            vec![TestVariant::Sloppy]
        } else {
            vec![TestVariant::Sloppy, TestVariant::Strict]
        }
    }
    /// Parse the small YAML subset used for dispatch decisions.
    pub fn parse(source: &str) -> Result<Self, String> {
        // Test262 includes a pair of legacy fixtures with bare CR line
        // endings. Normalize only metadata parsing; preserve the original
        // source bytes for execution and Function#toString semantics.
        let normalized = source.replace('\r', "\n");
        let frontmatter = extract_frontmatter(&normalized)?;
        let mut scan = FrontmatterScan::default();
        for line in frontmatter.lines() {
            scan.line(line);
        }
        Ok(scan.finish())
    }
}

/// The parser state carried from one frontmatter line to the next.
#[derive(Default)]
struct FrontmatterScan {
    metadata: TestMetadata,
    flags: Vec<String>,
    in_negative: bool,
    list: Option<MetadataList>,
}

impl FrontmatterScan {
    fn line(&mut self, line: &str) {
        let trimmed = line.trim();
        if self.open_list(trimmed) || self.negative_field(trimmed) {
            return;
        }
        if let Some(item) = trimmed.strip_prefix("-") {
            if let (Some(list), Some(value)) = (self.list, list_item(item)) {
                self.values_mut(list).push(value);
            }
        } else if !trimmed.is_empty() && !line.starts_with(' ') {
            self.list = None;
            self.in_negative = false;
        }
    }

    /// Start a list when `trimmed` opens one, adding its inline values.
    fn open_list(&mut self, trimmed: &str) -> bool {
        let Some(list) = LIST_KEYS
            .iter()
            .find(|(key, _)| trimmed.starts_with(*key))
            .map(|(_, list)| *list)
        else {
            return false;
        };
        self.values_mut(list).extend(list_after_colon(trimmed));
        self.list = Some(list);
        self.in_negative = false;
        true
    }

    /// Handle the `negative:` block and its `phase`/`type` fields.
    fn negative_field(&mut self, trimmed: &str) -> bool {
        if trimmed == "negative:" {
            self.list = None;
            self.in_negative = true;
        } else if !self.in_negative {
            return false;
        } else if trimmed.starts_with("phase:") {
            self.metadata.negative_phase = value_after_colon(trimmed);
        } else if trimmed.starts_with("type:") {
            self.metadata.negative_type = value_after_colon(trimmed);
        } else {
            return false;
        }
        true
    }

    fn values_mut(&mut self, list: MetadataList) -> &mut Vec<String> {
        match list {
            MetadataList::Flags => &mut self.flags,
            MetadataList::Includes => &mut self.metadata.includes,
            MetadataList::Features => &mut self.metadata.features,
        }
    }

    fn finish(self) -> TestMetadata {
        let FrontmatterScan {
            mut metadata,
            flags,
            ..
        } = self;
        metadata.is_module = flags.iter().any(|flag| flag == "module");
        metadata.is_async = flags.iter().any(|flag| flag == "async");
        metadata.is_raw = flags.iter().any(|flag| flag == "raw");
        metadata.only_strict = flags.iter().any(|flag| flag == "onlyStrict");
        metadata.no_strict = flags.iter().any(|flag| flag == "noStrict");
        metadata.can_block = flags.iter().any(|flag| flag == "CanBlockIsTrue");
        metadata
    }
}

fn extract_frontmatter(source: &str) -> Result<&str, String> {
    // Test262's packaging and lint tools search the source for frontmatter,
    // including cases whose executable preamble precedes that metadata.
    let Some((_, body)) = source.split_once("/*---") else {
        return Ok("");
    };
    let Some(end_offset) = body.find("---*/") else {
        return Err("unterminated test262 frontmatter".into());
    };
    Ok(&body[..end_offset])
}

fn value_after_colon(line: &str) -> Option<String> {
    line.split_once(':')
        .map(|(_, value)| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn list_after_colon(line: &str) -> Vec<String> {
    let Some((_, raw)) = line.split_once(':') else {
        return Vec::new();
    };
    raw.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .filter_map(list_item)
        .collect()
}

fn list_item(item: &str) -> Option<String> {
    let item = item.trim().trim_matches(['\'', '"']);
    (!item.is_empty()).then(|| item.to_string())
}
