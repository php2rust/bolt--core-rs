//! PHP's `array_rand()`: with the same seed, the same entries.
//!
//! For one entry of an array with gaps, PHP chooses a place in the memory of
//! the array, and again when the place is empty. So the gaps that
//! `array_filter()` leaves change the result.

use php2rs_compatibility_tools::value::random::mt_rand_range;

/// The size of a new array in PHP.
const FIRST_SIZE: usize = 8;

fn random(count: usize) -> usize {
    let last = i64::try_from(count).unwrap_or(i64::MAX) - 1;
    let index = mt_rand_range(0, last).unwrap_or_default();
    usize::try_from(index).unwrap_or_default()
}

/// The places of an array to which PHP added entries with these keys, in
/// rising order. An empty place is `None`, the others have the number of the
/// entry. PHP keeps gaps only as long as they are not too large.
fn places(keys: &[usize]) -> Vec<Option<usize>> {
    let mut places: Vec<Option<usize>> = Vec::new();
    let mut size = FIRST_SIZE;
    let mut has_gaps = keys.first().is_none_or(|&key| key < FIRST_SIZE);
    for (entry, &key) in keys.iter().enumerate() {
        while has_gaps && key >= size {
            if key / 2 < size && size / 2 < entry {
                size *= 2;
            } else {
                has_gaps = false;
                places.retain(Option::is_some);
            }
        }
        if has_gaps {
            places.resize(key, None);
        }
        places.push(Some(entry));
    }
    places
}

/// `array_rand($entries)` for entries with these keys: the number of the
/// chosen entry.
pub(super) fn one(keys: &[usize]) -> Option<usize> {
    if keys.is_empty() {
        return None;
    }
    let places = places(keys);
    if keys.len() * 2 < places.len() {
        return Some(random(keys.len()));
    }
    loop {
        if let Some(entry) = places[random(places.len())] {
            return Some(entry);
        }
    }
}

/// `array_rand($entries, $amount)` for more than one entry: the numbers of the
/// chosen entries in rising order, `None` when there are not enough.
pub(super) fn many(count: usize, amount: usize) -> Option<Vec<usize>> {
    if amount == 0 || amount > count {
        return None;
    }
    // To choose most of the entries, PHP chooses those that it leaves out.
    let is_inverse = amount > count / 2;
    let mut left = if is_inverse { count - amount } else { amount };
    let mut is_marked = vec![false; count];
    while left > 0 {
        let place = &mut is_marked[random(count)];
        if !*place {
            *place = true;
            left -= 1;
        }
    }
    let chosen = (0..count).filter(|&entry| is_marked[entry] != is_inverse);
    Some(chosen.collect())
}

#[cfg(test)]
mod tests {
    use php2rs_compatibility_tools::value::random::mt_srand;
    use rstest::rstest;
    use serde::Deserialize;

    use super::{many, one};

    #[derive(Deserialize)]
    struct Case {
        keys: Vec<usize>,
        amount: usize,
        seed: i64,
        chosen: Vec<Vec<usize>>,
    }

    #[rstest]
    fn chooses_as_php(
        #[values("one", "full", "gaps", "start", "end", "far", "large", "late")] list: &str,
        #[values(1, 2, 4)] amount: usize,
    ) {
        let cases = include_str!("../../tests/data/array_rand.json");
        let cases: serde_json::Value = serde_json::from_str(cases).unwrap();
        let Some(case) = cases.get(format!("{list}_{amount}")) else {
            // The list is too short.
            return;
        };
        let case: Case = serde_json::from_value(case.clone()).unwrap();
        mt_srand(case.seed);
        let chosen: Vec<Vec<usize>> = (0..case.chosen.len())
            .filter_map(|_| match case.amount {
                1 => one(&case.keys).map(|entry| vec![entry]),
                amount => many(case.keys.len(), amount),
            })
            .collect();
        assert_eq!(chosen, case.chosen);
    }
}
