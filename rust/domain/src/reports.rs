//! Bounded affiliate CSV import with unbounded counters and decimal arithmetic.
use crate::{
    DomainError, Result,
    numbers::{PythonNumber, round_float},
    text,
};
use bigdecimal::{BigDecimal, RoundingMode};
use num_bigint::BigInt;
use num_traits::{Signed, Zero};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Number, Value};
use std::{collections::BTreeMap, num::NonZeroU64, path::Path, str::FromStr, sync::OnceLock};
use unicode_general_category::{GeneralCategory, get_general_category};

mod integer_json {
    use super::*;
    pub fn serialize<S: Serializer>(
        value: &BigInt,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        let number = Number::from_str(&value.to_string()).map_err(serde::ser::Error::custom)?;
        number.serialize(serializer)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<BigInt, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let text = match &value {
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.clone(),
            _ => return Err(serde::de::Error::custom("integer required")),
        };
        BigInt::from_str(&text).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CampaignRow {
    pub campaign: String,
    pub video_id: String,
    pub platform: String,
    #[serde(with = "integer_json")]
    pub views: BigInt,
    #[serde(with = "integer_json")]
    pub clicks: BigInt,
    #[serde(with = "integer_json")]
    pub orders: BigInt,
    /// Exact cents text; never convert money through f64 for rendering or totals.
    pub commission: String,
    pub cvr_percent: Value,
    pub rpm_commission: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportSummary {
    pub rows: Vec<CampaignRow>,
    #[serde(with = "integer_json")]
    pub views: BigInt,
    #[serde(with = "integer_json")]
    pub clicks: BigInt,
    #[serde(with = "integer_json")]
    pub orders: BigInt,
    pub commission: String,
}

#[derive(Debug, Clone)]
struct Money {
    value: BigDecimal,
    negative_zero: bool,
}

fn decimal_precision() -> Result<NonZeroU64> {
    NonZeroU64::new(28).ok_or_else(|| DomainError::new("RuntimeError", "invalid decimal context"))
}

fn decimal_parse_error(signal: &str) -> DomainError {
    DomainError::new(
        "decimal.InvalidOperation",
        format!("[<class 'decimal.{signal}'>]"),
    )
}

/// Decimal() validates against libmpdec's 64-bit constructor limits, which are
/// wider than the arithmetic context but narrower than BigDecimal's i64 scale.
/// Reject before with_precision_round can overflow its scale adjustment.
fn parse_decimal(value: &str) -> Result<BigDecimal> {
    let number = BigDecimal::from_str(value).map_err(|_| {
        static SYNTAX: OnceLock<std::result::Result<regex::Regex, String>> = OnceLock::new();
        let syntax = SYNTAX.get_or_init(|| {
            regex::Regex::new(r"^[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?$")
                .map_err(|error| error.to_string())
        });
        match syntax {
            Ok(syntax) if syntax.is_match(value) => decimal_parse_error("InvalidOperation"),
            Ok(_) => decimal_parse_error("ConversionSyntax"),
            Err(error) => DomainError::new("RuntimeError", error),
        }
    })?;
    // Python 3.12/libmpdec on the application's x64 targets.
    const MAX_EMAX: i128 = 999_999_999_999_999_999;
    const MIN_ETINY: i128 = -1_999_999_999_999_999_997;
    let exponent = -i128::from(number.as_bigint_and_exponent().1);
    let adjusted = exponent + i128::from(number.digits()) - 1;
    if exponent < MIN_ETINY || adjusted > MAX_EMAX {
        return Err(decimal_parse_error("InvalidOperation"));
    }
    Ok(number)
}

fn context_round(value: &BigDecimal) -> Result<BigDecimal> {
    let result = value.with_precision_round(decimal_precision()?, RoundingMode::HalfEven);
    if !result.is_zero()
        && i128::from(result.digits()) - i128::from(result.as_bigint_and_exponent().1) - 1 > 999999
    {
        return Err(DomainError::new(
            "decimal.Overflow",
            "[<class 'decimal.Overflow'>]",
        ));
    }
    // Decimal's default Etiny is Emin - precision + 1.
    Ok(if result.as_bigint_and_exponent().1 > 1_000_026 {
        result.with_scale_round(1_000_026, RoundingMode::HalfEven)
    } else {
        result
    })
}

fn power10(exponent: u64) -> Result<BigInt> {
    let exponent: u32 = exponent.try_into().map_err(|_| {
        DomainError::new(
            "decimal.InvalidOperation",
            "[<class 'decimal.InvalidOperation'>]",
        )
    })?;
    Ok(BigInt::from(10).pow(exponent))
}

/// Truncate into a bounded decimal window while retaining the sticky bit.
fn window(value: &BigDecimal, scale: i64) -> Result<(BigInt, bool)> {
    let (coefficient, old_scale) = value.as_bigint_and_exponent();
    if coefficient.is_zero() {
        return Ok((BigInt::zero(), false));
    }
    if scale >= old_scale {
        return Ok((
            coefficient
                * power10(
                    (i128::from(scale) - i128::from(old_scale))
                        .try_into()
                        .map_err(|_| DomainError::value("decimal exponent out of range"))?,
                )?,
            false,
        ));
    }
    let cut = i128::from(old_scale) - i128::from(scale);
    if cut >= i128::from(value.digits()) {
        return Ok((BigInt::zero(), true));
    }
    let factor = power10(
        cut.try_into()
            .map_err(|_| DomainError::value("decimal exponent out of range"))?,
    )?;
    Ok((&coefficient / &factor, !(&coefficient % factor).is_zero()))
}

fn context_add(a: &BigDecimal, b: &BigDecimal) -> Result<BigDecimal> {
    if a.is_zero() {
        return context_round(b);
    }
    if b.is_zero() {
        return context_round(a);
    }
    let integral = (i128::from(a.digits()) - i128::from(a.as_bigint_and_exponent().1))
        .max(i128::from(b.digits()) - i128::from(b.as_bigint_and_exponent().1));
    let scale: i64 = (29 - integral).try_into().map_err(|_| {
        DomainError::new(
            "decimal.InvalidOperation",
            "[<class 'decimal.InvalidOperation'>]",
        )
    })?;
    let (a, sticky_a) = window(a, scale)?;
    let (b, sticky_b) = window(b, scale)?;
    let total = a + b;
    let digits = total.to_string().len();
    let shift = digits.saturating_sub(28);
    if shift == 0 {
        return context_round(&BigDecimal::new(total, scale));
    }
    let factor = power10(shift as u64)?;
    let mut quotient = &total / &factor;
    let remainder = &total % &factor;
    let twice = &remainder * 2;
    if twice > factor || (twice == factor && (sticky_a || sticky_b || !(&quotient % 2u8).is_zero()))
    {
        quotient += 1;
    }
    context_round(&BigDecimal::new(quotient, scale - shift as i64))
}

fn divide_by_integer(value: &BigDecimal, divisor: &BigInt) -> Result<BigDecimal> {
    if value.is_zero() {
        return Ok(BigDecimal::zero());
    }
    let (coefficient, scale) = value.as_bigint_and_exponent();
    let mut exponent = coefficient.to_string().len() as i64 - divisor.to_string().len() as i64;
    let smaller = if exponent >= 0 {
        coefficient < divisor * power10(exponent as u64)?
    } else {
        &coefficient * power10((-exponent) as u64)? < *divisor
    };
    if smaller {
        exponent -= 1;
    }
    let shift = 27 - exponent;
    let (numerator, denominator) = if shift >= 0 {
        (coefficient * power10(shift as u64)?, divisor.clone())
    } else {
        (coefficient, divisor * power10((-shift) as u64)?)
    };
    let mut quotient = &numerator / &denominator;
    let remainder = &numerator % &denominator;
    let twice = &remainder * 2;
    if twice > denominator || (twice == denominator && !(&quotient % 2u8).is_zero()) {
        quotient += 1;
    }
    let result_scale = scale.checked_add(shift).ok_or_else(|| {
        DomainError::new(
            "decimal.InvalidOperation",
            "[<class 'decimal.InvalidOperation'>]",
        )
    })?;
    context_round(&BigDecimal::new(quotient, result_scale))
}

impl Money {
    fn parse(value: &str) -> Result<Self> {
        let value = text::strip(value);
        let normalized: String = value
            .chars()
            .filter(|c| *c != '_')
            .map(|c| text::decimal_digit(c).map_or(c, |n| char::from(b'0' + n)))
            .collect();
        let lower = normalized.to_lowercase();
        let unsigned = lower.strip_prefix(['+', '-']).unwrap_or(&lower);
        if matches!(unsigned, "inf" | "infinity")
            || unsigned
                .strip_prefix("nan")
                .or_else(|| unsigned.strip_prefix("snan"))
                .is_some_and(|tail| tail.chars().all(|c| c.is_ascii_digit()))
        {
            return Err(DomainError::value(
                "hoa hồng cần hữu hạn và không vượt 10^18 đơn vị",
            ));
        }
        let number = parse_decimal(&normalized)?;
        let absolute = context_round(&number.abs())?;
        if absolute > 1_000_000_000_000_000_000u64 {
            return Err(DomainError::value(
                "hoa hồng cần hữu hạn và không vượt 10^18 đơn vị",
            ));
        }
        Ok(Self {
            negative_zero: number.is_zero() && normalized.starts_with('-'),
            value: number,
        })
    }
    fn add(&self, other: &Self) -> Result<Self> {
        let value = context_add(&self.value, &other.value)?;
        Ok(Self {
            negative_zero: value.is_zero() && self.negative_zero && other.negative_zero,
            value,
        })
    }
    fn cents(&self) -> String {
        let value = self.value.with_scale_round(2, RoundingMode::HalfUp);
        let mut text = format!("{value:.2}");
        if value.is_zero() && self.negative_zero {
            text.insert(0, '-');
        }
        text
    }
}

fn repr(value: &str) -> String {
    let quote = if value.contains('\'') && !value.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if c != ' '
                && matches!(
                    get_general_category(c),
                    GeneralCategory::Control
                        | GeneralCategory::Format
                        | GeneralCategory::Surrogate
                        | GeneralCategory::PrivateUse
                        | GeneralCategory::Unassigned
                        | GeneralCategory::LineSeparator
                        | GeneralCategory::ParagraphSeparator
                        | GeneralCategory::SpaceSeparator
                ) =>
            {
                let point = c as u32;
                if point <= 0xff {
                    out.push_str(&format!("\\x{point:02x}"));
                } else if point <= 0xffff {
                    out.push_str(&format!("\\u{point:04x}"));
                } else {
                    out.push_str(&format!("\\U{point:08x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

fn parse_integer(value: &str) -> Result<BigInt> {
    // int() parses ASCII whitespace separately from str.strip(); C0 FS/GS/RS/US
    // are stripped by str.strip but rejected in an integer literal.
    let source = value.trim();
    let unsigned = source.strip_prefix(['+', '-']).unwrap_or(source);
    let mut normalized = String::new();
    if source.starts_with('-') {
        normalized.push('-');
    }
    let mut previous_digit = false;
    let mut digits = 0;
    for (index, c) in unsigned.char_indices() {
        if let Some(digit) = text::decimal_digit(c) {
            normalized.push(char::from(b'0' + digit));
            previous_digit = true;
            digits += 1;
        } else if c == '_'
            && previous_digit
            && unsigned[index + 1..]
                .chars()
                .next()
                .and_then(text::decimal_digit)
                .is_some()
        {
            previous_digit = false;
        } else {
            return Err(DomainError::value(format!(
                "invalid literal for int() with base 10: {}",
                repr(value)
            )));
        }
    }
    if !previous_digit {
        return Err(DomainError::value(format!(
            "invalid literal for int() with base 10: {}",
            repr(value)
        )));
    }
    let maximum = std::env::var("PYTHONINTMAXSTRDIGITS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(4300);
    if maximum != 0 && digits > maximum {
        return Err(DomainError::value(format!(
            "Exceeds the limit ({maximum} digits) for integer string conversion: value has {digits} digits; use sys.set_int_max_str_digits() to increase the limit"
        )));
    }
    BigInt::from_str(&normalized).map_err(|_| {
        DomainError::value(format!(
            "invalid literal for int() with base 10: {}",
            repr(value)
        ))
    })
}

struct Aggregate {
    campaign: String,
    video_id: String,
    platform: String,
    views: BigInt,
    clicks: BigInt,
    orders: BigInt,
    commission: Money,
}

pub fn parse_report(text: &str, limit: usize) -> Result<ReportSummary> {
    parse_report_with_cancel(text, limit, || Ok(()))
}

pub fn parse_report_with_cancel<F: FnMut() -> Result<()>>(
    value: &str,
    limit: usize,
    mut cancelled: F,
) -> Result<ReportSummary> {
    if value.len() > 10_000_000 {
        return Err(DomainError::value("Chọn CSV báo cáo hợp lệ, tối đa 10 MB."));
    }
    let first_record = value.strip_prefix('\u{feff}').unwrap_or(value);
    // Rust csv skips blank records; Python DictReader takes the first record as
    // its header, even when empty. Preserve rejection instead of repairing it.
    if first_record.starts_with(['\r', '\n']) {
        return Err(DomainError::value(
            "CSV thiếu một trong các cột: campaign, clicks, commission, orders, platform, video_id, views",
        ));
    }
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        // csv already consumes one UTF-8 BOM, as Python's utf-8-sig decoder
        // does. Passing a pre-stripped buffer would incorrectly consume two.
        .from_reader(value.as_bytes());
    let headers = reader
        .headers()
        .map_err(|error| DomainError::new("_csv.Error", error.to_string()))?
        .clone();
    if headers.iter().any(|field| field.chars().count() > 131072) {
        return Err(DomainError::new(
            "_csv.Error",
            "field larger than field limit (131072)",
        ));
    }
    let required = [
        "campaign",
        "clicks",
        "commission",
        "orders",
        "platform",
        "video_id",
        "views",
    ];
    if !required
        .iter()
        .all(|key| headers.iter().any(|header| header == *key))
    {
        return Err(DomainError::value(format!(
            "CSV thiếu một trong các cột: {}",
            required.join(", ")
        )));
    }
    let columns: BTreeMap<_, _> = headers
        .iter()
        .enumerate()
        .map(|(index, name)| (name.to_owned(), index))
        .collect();
    let mut indices = BTreeMap::new();
    let mut rows: Vec<Aggregate> = Vec::new();
    for (index, record) in reader.records().enumerate() {
        cancelled()?;
        let row = index + 1;
        if row > limit {
            return Err(DomainError::value("CSV có quá nhiều dòng."));
        }
        let record = record.map_err(|error| DomainError::new("_csv.Error", error.to_string()))?;
        if record.iter().any(|field| field.chars().count() > 131072) {
            return Err(DomainError::new(
                "_csv.Error",
                "field larger than field limit (131072)",
            ));
        }
        let get = |key: &str| record.get(columns[key]);
        let fields = (|| -> Result<(String, String, String, BigInt, BigInt, BigInt, Money)> {
            let text_field = |key| {
                get(key).map(text::strip).ok_or_else(|| {
                    DomainError::new(
                        "AttributeError",
                        "'NoneType' object has no attribute 'strip'",
                    )
                })
            };
            let (campaign, video, platform) = (
                text_field("campaign")?,
                text_field("video_id")?,
                text_field("platform")?,
            );
            if campaign.is_empty() || video.is_empty() || platform.is_empty() {
                return Err(DomainError::value(
                    "thiếu mã chiến dịch, video hoặc nền tảng",
                ));
            }
            let count = |key| {
                get(key).ok_or_else(||DomainError::new("TypeError","int() argument must be a string, a bytes-like object or a real number, not 'NoneType'")).and_then(parse_integer)
            };
            let (views, clicks, orders) = (count("views")?, count("clicks")?, count("orders")?);
            let commission = Money::parse(text_field("commission")?)?;
            if views.is_negative()
                || clicks.is_negative()
                || orders.is_negative()
                || commission.value.is_negative()
                || orders > clicks
            {
                return Err(DomainError::value("giá trị âm hoặc số đơn vượt số click"));
            }
            Ok((
                campaign.to_owned(),
                video.to_owned(),
                platform.to_owned(),
                views,
                clicks,
                orders,
                commission,
            ))
        })();
        let (campaign, video_id, platform, mut views, mut clicks, mut orders, mut commission) =
            fields.map_err(|error| {
                if matches!(
                    error.kind.as_str(),
                    "TypeError" | "ValueError" | "KeyError" | "decimal.InvalidOperation"
                ) {
                    DomainError::value(format!("Dòng {row} không hợp lệ: {}", error.message))
                } else {
                    error
                }
            })?;
        let key = (campaign.clone(), video_id.clone(), platform.clone());
        if let Some(&old_index) = indices.get(&key) {
            let old: &Aggregate = &rows[old_index];
            views += &old.views;
            clicks += &old.clicks;
            orders += &old.orders;
            commission = commission.add(&old.commission)?;
            rows[old_index] = Aggregate {
                campaign,
                video_id,
                platform,
                views,
                clicks,
                orders,
                commission,
            };
        } else {
            indices.insert(key, rows.len());
            rows.push(Aggregate {
                campaign,
                video_id,
                platform,
                views,
                clicks,
                orders,
                commission,
            });
        }
    }
    let mut sorted: Vec<_> = rows
        .into_iter()
        .map(|row| context_round(&row.commission.value).map(|sort| (row, sort)))
        .collect::<Result<_>>()?;
    sorted.sort_by(|(_, a), (_, b)| b.cmp(a));
    let mut output = Vec::new();
    let (mut views, mut clicks, mut orders) = (BigInt::zero(), BigInt::zero(), BigInt::zero());
    let mut total = BigDecimal::zero();
    for (row, _) in sorted {
        views += &row.views;
        clicks += &row.clicks;
        orders += &row.orders;
        let commission = row.commission.cents();
        total = context_add(
            &total,
            &BigDecimal::from_str(&commission)
                .map_err(|error| DomainError::value(error.to_string()))?,
        )?;
        let cvr_percent = if row.clicks.is_zero() {
            Value::from(0)
        } else {
            serde_json::to_value(round_float(
                PythonNumber::Integer(row.orders.clone())
                    .true_divide(&PythonNumber::Integer(row.clicks.clone()))?
                    * 100.0,
                2,
            )?)
            .map_err(|error| DomainError::value(error.to_string()))?
        };
        let rpm = if row.views.is_zero() {
            Money {
                value: BigDecimal::zero(),
                negative_zero: false,
            }
        } else {
            let divided = divide_by_integer(&row.commission.value, &row.views)?;
            let multiplied = context_round(&(divided * BigDecimal::from(1000)))?;
            Money {
                value: multiplied,
                negative_zero: row.commission.negative_zero,
            }
        };
        output.push(CampaignRow {
            campaign: row.campaign,
            video_id: row.video_id,
            platform: row.platform,
            views: row.views,
            clicks: row.clicks,
            orders: row.orders,
            commission,
            cvr_percent,
            rpm_commission: rpm.cents(),
        });
    }
    Ok(ReportSummary {
        rows: output,
        views,
        clicks,
        orders,
        commission: Money {
            value: total,
            negative_zero: false,
        }
        .cents(),
    })
}

pub fn prepare_report(path: &Path) -> Result<ReportSummary> {
    prepare_report_with_cancel(path, || Ok(()))
}

pub fn prepare_report_with_cancel<F: FnMut() -> Result<()>>(
    path: &Path,
    cancelled: F,
) -> Result<ReportSummary> {
    if !path.is_file()
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("csv"))
        || path
            .metadata()
            .map_err(|error| DomainError::new("OSError", error.to_string()))?
            .len()
            > 10_000_000
    {
        return Err(DomainError::value("Chọn CSV báo cáo hợp lệ, tối đa 10 MB."));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| DomainError::new("OSError", error.to_string()))?;
    parse_report_with_cancel(&text, 100_000, cancelled)
}

#[cfg(test)]
mod tests {
    use super::*;
    const HEADER: &str = "campaign,video_id,platform,views,clicks,orders,commission\n";
    #[test]
    fn groups_exact_decimals_and_sums_displayed_cents() -> Result<()> {
        let report = parse_report(
            &(HEADER.to_owned() + "B,v,p,1000,10,1,0.005\nA,v,p,1,1,0,0.005\nB,v,p,0,0,0,0.005\n"),
            100,
        )?;
        assert_eq!(report.rows[0].campaign, "B");
        assert_eq!(report.rows[0].commission, "0.01");
        assert_eq!(report.rows[1].commission, "0.01");
        assert_eq!(report.commission, "0.02");
        Ok(())
    }
    #[test]
    fn tiny_exponents_and_signed_zero_do_not_allocate_exponent_sized_buffers() -> Result<()> {
        let report = parse_report(
            &(HEADER.to_owned() + "A,v,p,1,1,0,1e-99999999\nB,v,p,1,1,0,-0\n"),
            100,
        )?;
        assert_eq!(report.rows[0].commission, "0.00");
        assert_eq!(report.rows[1].commission, "-0.00");
        assert_eq!(report.commission, "0.00");
        Ok(())
    }

    #[test]
    fn rejects_out_of_range_constructor_exponents_without_panicking() {
        for text in [
            "1e-9223372036854775807",
            "1e-9223372036854775806",
            "1e-9223372036854775781",
            "1e9223372036854775806",
            "0e-9223372036854775807",
            "1e-1999999999999999998",
            "1e1000000000000000000",
            "12345e999999999999999999",
        ] {
            let csv = HEADER.to_owned() + "A,v,p,1,1,1," + text + "\n";
            assert_eq!(
                parse_report(&csv, 100)
                    .err()
                    .map(|error| (error.kind, error.message)),
                Some((
                    "ValueError".into(),
                    "Dòng 1 không hợp lệ: [<class 'decimal.InvalidOperation'>]".into()
                )),
                "{text}"
            );
        }
    }

    #[test]
    fn preserves_valid_constructor_extremes_and_arithmetic_overflow_distinction() -> Result<()> {
        for text in [
            "1e-1999999999999999997",
            "0e-1999999999999999997",
            "0e999999999999999999",
            "0.00000e1000000000000000000",
        ] {
            let csv = HEADER.to_owned() + "A,v,p,1,1,1," + text + "\n";
            assert_eq!(
                parse_report(&csv, 100)?.rows[0].commission,
                "0.00",
                "{text}"
            );
        }
        let csv = HEADER.to_owned() + "A,v,p,1,1,1,1e999999999999999999\n";
        assert_eq!(
            parse_report(&csv, 100).err().map(|error| error.kind),
            Some("decimal.Overflow".into())
        );
        Ok(())
    }

    #[test]
    fn consumes_only_one_bom_and_preserves_unused_extra_columns() -> Result<()> {
        let csv = "\u{feff}\u{feff}".to_owned() + HEADER + "A,v,p,1,1,1,0\n";
        assert_eq!(parse_report(&csv,100).err().map(|error|error.message),Some("CSV thiếu một trong các cột: campaign, clicks, commission, orders, platform, video_id, views".into()));
        let csv = "\u{feff}\u{feff}extra,".to_owned() + HEADER + "ignored,A,v,p,1,1,1,0\n";
        assert_eq!(parse_report(&csv, 100)?.rows.len(), 1);
        Ok(())
    }
    #[test]
    fn invalid_finite_money_and_limit_keep_original_categories() {
        assert_eq!(
            parse_report(&(HEADER.to_owned() + "A,v,p,1,1,0,NaN\n"), 100)
                .err()
                .map(|error| error.message),
            Some("Dòng 1 không hợp lệ: hoa hồng cần hữu hạn và không vượt 10^18 đơn vị".into())
        );
        assert_eq!(
            parse_report(&(HEADER.to_owned() + "A,v,p,1,1,0,0\n"), 0)
                .err()
                .map(|error| error.message),
            Some("CSV có quá nhiều dòng.".into())
        );
    }

    #[test]
    fn rejects_a_blank_first_header_record_like_dictreader() {
        for prefix in ["\n", "\r", "\r\n", "\u{feff}\n"] {
            let value = prefix.to_owned() + HEADER + "A,v,p,1,1,0,0\n";
            assert_eq!(parse_report(&value,100).err().map(|error|error.message),Some("CSV thiếu một trong các cột: campaign, clicks, commission, orders, platform, video_id, views".into()));
        }
    }

    #[test]
    fn cancellation_is_checked_before_validating_the_next_row() {
        let value = HEADER.to_owned() + "A,v,p,1,1,0,0\nB,v,p,1,1,0,invalid\n";
        let mut calls = 0;
        let result = parse_report_with_cancel(&value, 100, || {
            calls += 1;
            if calls == 2 {
                Err(DomainError::new("TaskCancelled", "Đã hủy"))
            } else {
                Ok(())
            }
        });
        assert_eq!(calls, 2);
        assert_eq!(
            result.err().map(|error| error.kind),
            Some("TaskCancelled".into())
        );
    }
    #[test]
    fn python_integer_parsing_and_sticky_decimal_ties() -> Result<()> {
        assert_eq!(parse_integer(" +١_٢ ")?, BigInt::from(12));
        assert_eq!(
            parse_integer("\u{1c}10\u{1f}")
                .err()
                .map(|error| error.message),
            Some("invalid literal for int() with base 10: '\\x1c10\\x1f'".into())
        );
        let a = BigDecimal::from_str("1.0000000000000000000000000005")
            .map_err(|e| DomainError::value(e.to_string()))?;
        let tiny =
            BigDecimal::from_str("1e-99999999").map_err(|e| DomainError::value(e.to_string()))?;
        assert_eq!(
            context_add(&a, &tiny)?.to_string(),
            "1.000000000000000000000000001"
        );
        Ok(())
    }

    #[test]
    fn invalid_integer_repr_escapes_nonprintable_unicode_like_python() {
        for (input, expected) in [
            ("\u{200b}", "'\\u200b'"),
            ("\u{a0}x\u{a0}", "'\\xa0x\\xa0'"),
            ("\u{2028}x\u{2028}", "'\\u2028x\\u2028'"),
            ("\u{378}", "'\\u0378'"),
            ("\u{e000}", "'\\ue000'"),
            ("\u{e0001}", "'\\U000e0001'"),
        ] {
            assert_eq!(
                parse_integer(input).err().map(|error| error.message),
                Some(format!(
                    "invalid literal for int() with base 10: {expected}"
                ))
            );
        }
    }

    #[test]
    fn nan_payload_must_be_decimal_digits() {
        let csv = HEADER.to_owned() + "A,v,p,1,1,0,NaNbad\n";
        assert_eq!(
            parse_report(&csv, 100).err().map(|error| error.message),
            Some("Dòng 1 không hợp lệ: [<class 'decimal.ConversionSyntax'>]".into())
        );
    }
    #[test]
    fn serde_keeps_large_counts_as_json_numbers() -> Result<()> {
        let count: BigInt = BigInt::from(1) << 200u32;
        let report = ReportSummary {
            rows: vec![],
            views: count.clone(),
            clicks: BigInt::zero(),
            orders: BigInt::zero(),
            commission: "0.00".into(),
        };
        let value = serde_json::to_value(report).map_err(|e| DomainError::value(e.to_string()))?;
        assert_eq!(value["views"].to_string(), count.to_string());
        Ok(())
    }
}
