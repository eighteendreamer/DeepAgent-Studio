//! Display parity with the original chat-timeline/format.ts; ledger values stay exact.
use jiff::civil::Date;

pub(super) fn tokens(value: u64) -> String {
    if value < 1000 {
        return value.to_string();
    }
    let (unit, scale) = if value < 999_500 {
        ("k", 1000.)
    } else {
        ("M", 1_000_000.)
    };
    let rounded = (value as f64 / scale * 10.).round() / 10.;
    format!("{}{unit}", format!("{rounded:.1}").trim_end_matches(".0"))
}

pub(super) fn usd(amount: f64) -> String {
    if amount > 0. && amount < 0.000001 {
        "<$0.000001".into()
    } else {
        let precision = if amount > 0. && amount < 0.01 {
            6
        } else if amount > 0. && amount < 1. {
            4
        } else {
            2
        };
        format!("${amount:.precision$}")
    }
}

pub(super) fn date(value: Date) -> String {
    format!("{}年{}月{}日", value.year(), value.month(), value.day())
}

pub(super) fn axis(value: &str) -> String {
    if value.len() == 7 {
        format!("{}月", value[5..7].parse::<u8>().unwrap_or(0))
    } else {
        value
            .parse::<Date>()
            .map(|d| format!("{}月{}日", d.month(), d.day()))
            .unwrap_or_else(|_| value.into())
    }
}

pub(super) fn axis_ceiling(max: f64) -> f64 {
    if max <= 0. {
        return 1.;
    }
    let magnitude = 10f64.powf(max.log10().floor());
    (max / magnitude).ceil() * magnitude
}

pub(super) fn full_date(value: Date) -> String {
    let weekday = ["一", "二", "三", "四", "五", "六", "日"]
        [value.weekday().to_monday_zero_offset() as usize];
    format!("{}周{weekday}", date(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_token_and_usd_boundaries() {
        assert_eq!(axis_ceiling(0.), 1.);
        assert_eq!(axis_ceiling(9_800_000.), 10_000_000.);
        assert_eq!(axis_ceiling(120.), 200.);
        assert_eq!(
            full_date("2024-02-29".parse().unwrap()),
            "2024年2月29日周四"
        );
        for (value, expected) in [
            (0, "0"),
            (999, "999"),
            (1000, "1k"),
            (15_750, "15.8k"),
            (999_499, "999.5k"),
            (999_500, "1M"),
            (15_700_000, "15.7M"),
        ] {
            assert_eq!(tokens(value), expected);
        }
        for (value, expected) in [
            (0., "$0.00"),
            (0.0000001, "<$0.000001"),
            (0.000001, "$0.000001"),
            (0.009, "$0.009000"),
            (0.01, "$0.0100"),
            (1.25, "$1.25"),
        ] {
            assert_eq!(usd(value), expected);
        }
    }
}
