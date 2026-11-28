//! Immutable display snapshot. Rebuilt for ledger/range/model/year changes only;
//! hover, selection, scrolling and layout changes reuse it.
use super::model::{self, Counts, Day, Point};
use jiff::civil::Date;
use std::collections::BTreeMap;

#[derive(PartialEq)]
pub(super) struct Key {
    pub revision: u64,
    pub start: Date,
    pub end: Date,
    pub year: i16,
    pub model: Option<String>,
}

pub(super) struct Projection {
    pub points: Vec<Point>,
    pub total: Counts,
    pub annual: Vec<Point>,
    pub annual_total: Counts,
    pub models: Vec<String>,
    pub model_totals: Vec<(String, Counts)>,
}

impl Projection {
    pub fn new(days: &[Day], key: &Key) -> Self {
        let points = model::points(days, key.start, key.end, key.model.as_deref());
        let year_end = if key.year == key.end.year() {
            key.end
        } else {
            Date::new(key.year, 12, 31).unwrap()
        };
        let annual = model::points(
            days,
            Date::new(key.year, 1, 1).unwrap(),
            year_end,
            key.model.as_deref(),
        );
        // Aggregate each ledger model once. Previously every model rebuilt and
        // rescanned the entire range, including every other model's entries.
        let start = key.start.to_string();
        let end = key.end.to_string();
        let mut totals = BTreeMap::<String, Counts>::new();
        for day in days.iter().filter(|d| d.date >= start && d.date <= end) {
            for (name, counts) in &day.models {
                if key.model.as_ref().is_none_or(|m| m == name) {
                    totals.entry(name.clone()).or_default().add(counts);
                }
            }
        }
        let mut model_totals = totals
            .into_iter()
            .filter(|(_, v)| v.total() > 0)
            .collect::<Vec<_>>();
        model_totals.sort_by_key(|(_, v)| std::cmp::Reverse(v.total()));
        Self {
            total: model::sum(&points),
            annual_total: model::sum(&annual),
            points,
            annual,
            models: model::models(days),
            model_totals,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_pass_model_totals_match_original_projection_and_filter() {
        let days = vec![Day {
            date: "2024-02-29".into(),
            models: BTreeMap::from([
                (
                    "a".into(),
                    Counts {
                        input: 100,
                        output: 20,
                        cache_read: 80,
                        cost: Some(0.25),
                        ..Default::default()
                    },
                ),
                (
                    "b".into(),
                    Counts {
                        input: 10,
                        output: 2,
                        unpriced: 1,
                        ..Default::default()
                    },
                ),
            ]),
        }];
        let mut key = Key {
            revision: 1,
            start: "2024-02-28".parse().unwrap(),
            end: "2024-03-01".parse().unwrap(),
            year: 2024,
            model: None,
        };
        let p = Projection::new(&days, &key);
        assert_eq!(p.total.total(), 132);
        assert_eq!(
            p.model_totals.iter().map(|(_, v)| v.total()).sum::<u64>(),
            p.total.total()
        );
        assert_eq!(p.model_totals[0].1.cache_read, 80);
        assert_eq!(p.total.unpriced, 1);
        key.model = Some("a".into());
        let filtered = Projection::new(&days, &key);
        assert_eq!(filtered.model_totals.len(), 1);
        assert_eq!(filtered.total.total(), 120);
        assert_eq!(filtered.total.cost, Some(0.25));
        assert_eq!(filtered.annual_total.total(), 120);
    }
}
