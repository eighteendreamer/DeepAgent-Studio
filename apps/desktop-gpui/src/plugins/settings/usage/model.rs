use deepagent_app_core::cost_service::{DailyUsage, UsageTotals};
use jiff::{civil::Date, ToSpan};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Default)]
pub struct Counts {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_miss: u64,
    pub cache_write: u64,
    pub cost: Option<f64>,
    pub unpriced: u64,
}
impl Counts {
    pub fn total(&self) -> u64 {
        self.input + self.output
    }
    pub fn add(&mut self, other: &Self) {
        self.input += other.input;
        self.output += other.output;
        self.cache_read += other.cache_read;
        self.cache_miss += other.cache_miss;
        self.cache_write += other.cache_write;
        self.unpriced += other.unpriced;
        if let Some(cost) = other.cost {
            self.cost = Some(self.cost.unwrap_or(0.) + cost);
        }
    }
    pub fn cost_text(&self) -> String {
        match self.cost {
            Some(cost) => format!(
                "{}{}",
                if self.unpriced > 0 { "≥" } else { "≈" },
                super::format::usd(cost)
            ),
            None => {
                if self.unpriced > 0 {
                    "未定价".into()
                } else {
                    "—".into()
                }
            }
        }
    }
    pub fn rate(&self) -> String {
        if self.input == 0 {
            "—".into()
        } else {
            format!("{:.1}%", self.cache_read as f64 / self.input as f64 * 100.)
        }
    }
}
impl From<UsageTotals> for Counts {
    fn from(v: UsageTotals) -> Self {
        Self {
            input: v.input,
            output: v.output,
            cache_read: v.cache_read,
            cache_miss: v.cache_miss,
            cache_write: v.cache_write,
            cost: v.cost_usd,
            unpriced: v.unpriced_requests,
        }
    }
}
pub struct Day {
    pub date: String,
    pub models: BTreeMap<String, Counts>,
}
impl From<DailyUsage> for Day {
    fn from(v: DailyUsage) -> Self {
        Self {
            date: v.date,
            models: v.models.into_iter().map(|(k, v)| (k, v.into())).collect(),
        }
    }
}
#[derive(Clone)]
pub struct Point {
    pub date: String,
    pub counts: Counts,
}
pub fn points(days: &[Day], start: Date, end: Date, model: Option<&str>) -> Vec<Point> {
    let by_date: BTreeMap<_, _> = days.iter().map(|d| (d.date.as_str(), d)).collect();
    let mut result = Vec::new();
    let mut date = start;
    while date <= end {
        let key = date.to_string();
        let mut counts = Counts::default();
        if let Some(day) = by_date.get(key.as_str()) {
            for (key, value) in &day.models {
                if model.is_none_or(|m| m == key) {
                    counts.add(value);
                }
            }
        }
        result.push(Point { date: key, counts });
        date = date
            .checked_add(1.days())
            .expect("bounded usage date range");
    }
    result
}
pub fn sum(points: &[Point]) -> Counts {
    let mut counts = Counts::default();
    for p in points {
        counts.add(&p.counts);
    }
    counts
}
pub fn models(days: &[Day]) -> Vec<String> {
    days.iter()
        .flat_map(|d| d.models.keys().cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}
pub fn trend(points: &[Point], monthly: bool) -> Vec<(String, f64)> {
    let mut buckets = BTreeMap::new();
    for p in points {
        let key = if monthly {
            p.date[..7].to_owned()
        } else {
            p.date.clone()
        };
        *buckets.entry(key).or_insert(0.) += p.counts.total() as f64;
    }
    buckets.into_iter().collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_is_part_of_input_and_missing_dates_are_zero() {
        let days = vec![Day {
            date: "2024-02-29".into(),
            models: BTreeMap::from([
                (
                    "a".into(),
                    Counts {
                        input: 100,
                        output: 20,
                        cache_read: 80,
                        cost: Some(0.1),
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
        let rows = points(
            &days,
            "2024-02-28".parse().unwrap(),
            "2024-03-01".parse().unwrap(),
            None,
        );
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].counts.total(), 0);
        let total = sum(&rows);
        assert_eq!(total.total(), 132);
        assert_eq!(total.cache_read, 80);
        assert_eq!(total.unpriced, 1);
        assert!(total.cost_text().starts_with('≥'));
        let filtered = points(
            &days,
            "2024-02-29".parse().unwrap(),
            "2024-02-29".parse().unwrap(),
            Some("a"),
        );
        assert_eq!(sum(&filtered).total(), 120);
        assert_eq!(trend(&rows, true).len(), 2);
    }
}
