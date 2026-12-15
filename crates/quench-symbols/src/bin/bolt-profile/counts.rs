use super::*;

/// Adds each executed instruction's count from a callgrind profile. A position is absolute
/// (`0x...`), relative to the previous one (`+n`, `-n`) or the same (`*`); the cost line after
/// `calls=` is a call's inclusive cost, not its instruction's.
fn add_counts(profile: &str, counts: &mut Vec<(u64, u64)>) -> Result<(), String> {
    let file = fs::File::open(profile).map_err(|error| format!("{profile}: {error}"))?;
    let mut address = 0u64;
    let mut call_cost = false;
    for line in BufReader::new(file).lines() {
        let line = line.map_err(|error| format!("{profile}: {error}"))?;
        if line.starts_with("calls=") {
            call_cost = true;
            continue;
        }
        let mut fields = line.split_whitespace();
        let Some(position) = fields.next() else {
            continue;
        };
        address = if let Some(word) = position.strip_prefix("0x") {
            hex(word).ok_or_else(|| format!("{profile}: invalid instruction address {position}"))?
        } else if let Some(delta) = position.strip_prefix('+') {
            address + delta.parse::<u64>().map_err(|error| error.to_string())?
        } else if let Some(delta) = position.strip_prefix('-') {
            address - delta.parse::<u64>().map_err(|error| error.to_string())?
        } else if position == "*" {
            address
        } else {
            continue;
        };
        if std::mem::take(&mut call_cost) {
            continue;
        }
        if let Some(count) = fields.next().and_then(|count| count.parse::<u64>().ok()) {
            counts.push((address, count));
        }
    }
    Ok(())
}

/// The executed counts of `profiles`, with the `late` profiles' instructions that no other
/// profile executes counted once (`LATE_SAMPLE_COUNT`).
pub(super) fn counts_of(profiles: &[String], late: &[String]) -> Result<Vec<(u64, u64)>, String> {
    let mut counts = Vec::new();
    for profile in profiles {
        add_counts(profile, &mut counts)?;
    }
    let counts = coalesce(counts);
    let mut late_counts = Vec::new();
    for profile in late {
        add_counts(profile, &mut late_counts)?;
    }
    Ok(include_late(counts, late_counts))
}

fn include_late(mut counts: Vec<(u64, u64)>, late: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    // Only the original prefix remains sorted while new addresses are appended.
    let primary = counts.len();
    for (address, _) in coalesce(late) {
        if counts[..primary]
            .binary_search_by_key(&address, |&(known, _)| known)
            .is_err()
        {
            counts.push((address, LATE_SAMPLE_COUNT));
        }
    }
    coalesce(counts)
}

/// Sums the counts of each address, sorted by address.
fn coalesce(mut pairs: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    pairs.sort_by_key(|&(address, _)| address);
    let mut merged: Vec<(u64, u64)> = Vec::with_capacity(pairs.len());
    for (address, count) in pairs {
        match merged.last_mut() {
            Some(last) if last.0 == address => last.1 += count,
            _ => merged.push((address, count)),
        }
    }
    merged
}

#[test]
fn late_addresses_do_not_change_existing_samples() {
    let counts = include_late(vec![(10, 5), (20, 7)], vec![(1, 3), (2, 4), (20, 100)]);
    assert_eq!(
        counts,
        [
            (1, LATE_SAMPLE_COUNT),
            (2, LATE_SAMPLE_COUNT),
            (10, 5),
            (20, 7)
        ]
    );
}
