//! Decimal-safe USD arithmetic. Bounds round upward; never use binary floats for enforcement.
use crate::{Error, Result};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use std::{fmt, str::FromStr};
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Usd(pub u64);
impl Usd {
    pub fn times(self, count: u64) -> Result<Self> {
        self.0
            .checked_mul(count)
            .map(Self)
            .ok_or_else(|| Error::new(6, "COST_OVERFLOW", "Cost exceeds supported precision"))
    }
    pub fn plus(self, other: Self) -> Result<Self> {
        self.0
            .checked_add(other.0)
            .map(Self)
            .ok_or_else(|| Error::new(6, "COST_OVERFLOW", "Cost exceeds supported precision"))
    }
}
impl fmt::Display for Usd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{:06}", self.0 / 1_000_000, self.0 % 1_000_000)
    }
}
impl FromStr for Usd {
    type Err = Error;
    fn from_str(value: &str) -> Result<Self> {
        price_times(value, 1)
    }
}
impl Serialize for Usd {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}
impl<'de> Deserialize<'de> for Usd {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(D::Error::custom)
    }
}
pub fn price_times(value: &str, count: u64) -> Result<Usd> {
    let error = || {
        Error::new(
            6,
            "UNKNOWN_PRICING",
            "Price must be a nonnegative decimal with at most 12 decimal places",
        )
    };
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty()
        || fraction.len() > 12
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err(error());
    }
    let denominator = 10u128.pow(fraction.len() as u32);
    let numerator = whole
        .parse::<u128>()
        .map_err(|_| error())?
        .checked_mul(denominator)
        .and_then(|n| {
            n.checked_add(if fraction.is_empty() {
                0
            } else {
                fraction.parse::<u128>().ok()?
            })
        })
        .ok_or_else(error)?;
    let micros = numerator
        .checked_mul(u128::from(count))
        .and_then(|n| n.checked_mul(1_000_000))
        .ok_or_else(error)?
        .div_ceil(denominator);
    Ok(Usd(u64::try_from(micros).map_err(|_| error())?))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_and_upward_rounding() {
        assert_eq!(price_times("0.00000015", 10).unwrap(), Usd(2));
        assert_eq!(price_times("0.25", 4).unwrap().to_string(), "1.000000");
        assert!("-1".parse::<Usd>().is_err());
        assert!("NaN".parse::<Usd>().is_err());
        assert!("1e5".parse::<Usd>().is_err());
        assert!(Usd(u64::MAX).plus(Usd(1)).is_err());
    }
}
