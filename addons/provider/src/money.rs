//! Prices as whole nano-dollars, read and written with no floating point.

use anyhow::{Context, Result, bail};
use serde_json::{Number, Value};

const NANOS_PER_USD: i64 = 1_000_000_000;

/// An amount in USD, as nano-dollars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usd(pub i64);

impl std::str::FromStr for Usd {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let digits = text.strip_prefix('$').unwrap_or(text);
        let (whole, part) = digits.split_once('.').unwrap_or((digits, ""));
        let plain = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        if whole.is_empty() || !plain(whole) || !plain(part) || digits.ends_with('.') {
            bail!("{text:?} is not an amount in USD, such as 0.25");
        }
        if part.len() > 9 {
            bail!("{text:?} has more than 9 decimal places");
        }
        let nanos = format!("{whole}{part:0<9}")
            .parse()
            .with_context(|| format!("{text:?} is too large"))?;
        Ok(Self(nanos))
    }
}

impl std::fmt::Display for Usd {
    /// At least two decimal places, and no zeros after them.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let nanos = self.0.unsigned_abs();
        let per_usd = NANOS_PER_USD.unsigned_abs();
        let part = format!("{:09}", nanos % per_usd);
        let part = part.trim_end_matches('0');
        write!(f, "{sign}${}.{part:0<2}", nanos / per_usd)
    }
}

impl Usd {
    /// The number of dollars that the API reads for a rate. It rounds the
    /// number back to nano-dollars.
    pub fn to_json(self) -> Result<Value> {
        self.to_string()
            .replace('$', "")
            .parse::<Number>()
            .map(Value::Number)
            .context("cannot write the amount")
    }

    /// A dollar number of a response, for display.
    pub fn from_json(value: &Value) -> Option<Self> {
        let usd = value.as_f64()?;
        Some(Self((usd * NANOS_PER_USD as f64).round() as i64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_reads_and_prints_to_the_nano_dollar() {
        for (text, nanos, shown) in [
            ("0.10", 100_000_000, "$0.10"),
            ("$3", 3_000_000_000, "$3.00"),
            ("0.000000001", 1, "$0.000000001"),
            ("1250.5", 1_250_500_000_000, "$1250.50"),
        ] {
            let usd: Usd = text.parse().unwrap();
            assert_eq!(usd.0, nanos);
            assert_eq!(usd.to_string(), shown);
            assert_eq!(Usd::from_json(&usd.to_json().unwrap()), Some(usd));
        }
        for bad in [
            "",
            "-1",
            "1.",
            ".5",
            "1e3",
            "0.0000000001",
            "99999999999",
            "1,000",
        ] {
            assert!(bad.parse::<Usd>().is_err(), "{bad}");
        }
    }
}
