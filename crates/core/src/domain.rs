use std::fmt;
use time::Date;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationError {
    InvalidDate,
    InvalidRange,
    NegativeQuantity,
    InvalidCurrency,
    InvalidCurrencyExponent,
    InvalidName,
    InvalidExpiry,
    InvalidProgram,
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::InvalidDate => "Use a valid date in YYYY-MM-DD format",
            Self::InvalidRange => "End date must not precede start date",
            Self::NegativeQuantity => "Quantity must not be negative",
            Self::InvalidCurrency => "Currency must be a three-letter uppercase code",
            Self::InvalidCurrencyExponent => "Currency exponent must be between 0 and 4",
            Self::InvalidName => "Name must contain between 1 and 120 characters",
            Self::InvalidExpiry => "Expiry date conflicts with certification type or issue date",
            Self::InvalidProgram => "Renewal requirements are inconsistent",
        };
        f.write_str(message)
    }
}

impl std::error::Error for ValidationError {}

pub fn civil_date(value: &str) -> Result<Date, ValidationError> {
    let date = Date::parse(
        value,
        time::macros::format_description!("[year]-[month]-[day]"),
    )
    .map_err(|_| ValidationError::InvalidDate)?;
    if value.len() != 10 || value.starts_with("0000") || date.to_string() != value {
        return Err(ValidationError::InvalidDate);
    }
    Ok(date)
}

pub fn validate_name(value: &str) -> Result<(), ValidationError> {
    if !(1..=120).contains(&value.trim().chars().count()) {
        return Err(ValidationError::InvalidName);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateRange {
    start: Date,
    end: Date,
}

impl DateRange {
    pub fn new(start: Date, end: Date) -> Result<Self, ValidationError> {
        if end < start {
            return Err(ValidationError::InvalidRange);
        }
        Ok(Self { start, end })
    }

    pub fn start(self) -> Date {
        self.start
    }

    pub fn end(self) -> Date {
        self.end
    }

    pub fn contains(self, date: Date) -> bool {
        self.start <= date && date <= self.end
    }

    pub fn overlaps(self, other: Self) -> bool {
        self.start <= other.end && other.start <= self.end
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Quantity(i64);

impl Quantity {
    pub const SCALE: i64 = 1000;

    pub fn from_milliunits(value: i64) -> Result<Self, ValidationError> {
        if value < 0 {
            return Err(ValidationError::NegativeQuantity);
        }
        Ok(Self(value))
    }

    pub fn milliunits(self) -> i64 {
        self.0
    }

    pub fn checked_add(self, other: Self) -> Option<Self> {
        self.0.checked_add(other.0).map(Self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Money {
    minor_units: i64,
    currency: String,
    exponent: u8,
}

impl Money {
    pub fn new(minor_units: i64, currency: &str, exponent: u8) -> Result<Self, ValidationError> {
        if minor_units < 0 {
            return Err(ValidationError::NegativeQuantity);
        }
        if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
            return Err(ValidationError::InvalidCurrency);
        }
        if exponent > 4 {
            return Err(ValidationError::InvalidCurrencyExponent);
        }
        Ok(Self {
            minor_units,
            currency: currency.to_owned(),
            exponent,
        })
    }

    pub fn minor_units(&self) -> i64 {
        self.minor_units
    }

    pub fn currency(&self) -> &str {
        &self.currency
    }

    pub fn exponent(&self) -> u8 {
        self.exponent
    }

    pub fn checked_add(&self, other: &Self) -> Option<Self> {
        if self.currency != other.currency || self.exponent != other.exponent {
            return None;
        }
        Some(Self {
            minor_units: self.minor_units.checked_add(other.minor_units)?,
            currency: self.currency.clone(),
            exponent: self.exponent,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertificationKind {
    Renewable,
    FixedExpiry,
    Lifetime,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Certification {
    pub title: String,
    pub provider: Option<String>,
    pub kind: CertificationKind,
    pub issued_on: Option<Date>,
    pub expires_on: Option<Date>,
}

impl Certification {
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_name(&self.title)?;
        if let Some(provider) = &self.provider {
            validate_name(provider)?;
        }
        if self.kind == CertificationKind::Lifetime && self.expires_on.is_some() {
            return Err(ValidationError::InvalidExpiry);
        }
        if let (Some(issue), Some(expiry)) = (self.issued_on, self.expires_on) {
            DateRange::new(issue, expiry)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityKind {
    Course,
    Training,
    Conference,
    LearningPath,
    Lab,
    Exam,
    Workshop,
    Webinar,
    Publication,
    Teaching,
    SelfStudy,
    WorkExperience,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityStatus {
    Planned,
    Completed,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    pub title: String,
    pub provider: Option<String>,
    pub kind: ActivityKind,
    pub status: ActivityStatus,
    pub started_on: Option<Date>,
    pub completed_on: Option<Date>,
    pub hours: Option<Quantity>,
    pub official_credit: Option<Quantity>,
    pub claimed_credit: Option<Quantity>,
}

impl Activity {
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_name(&self.title)?;
        if let Some(provider) = &self.provider {
            validate_name(provider)?;
        }
        if let (Some(start), Some(end)) = (self.started_on, self.completed_on) {
            DateRange::new(start, end)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeeCadence {
    Unknown,
    None,
    Annual,
    PerCycle,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnualPeriod {
    Unknown,
    CalendarYear,
    Anniversary,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramRequirements {
    pub cycle_months: Option<u32>,
    pub credit_unit: Option<String>,
    pub cycle_minimum: Option<Quantity>,
    pub annual_minimum: Option<Quantity>,
    pub annual_period: AnnualPeriod,
    pub fee_cadence: FeeCadence,
    pub fee: Option<Money>,
}

impl ProgramRequirements {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.cycle_months == Some(0)
            || (self.credit_unit.is_none()
                && (self.cycle_minimum.is_some() || self.annual_minimum.is_some()))
            || (self.fee_cadence == FeeCadence::None && self.fee.is_some())
        {
            return Err(ValidationError::InvalidProgram);
        }
        if let Some(unit) = &self.credit_unit {
            validate_name(unit)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenewalCycle {
    pub period: DateRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialEventKind {
    Awarded,
    ExamPassed,
    Renewed,
    Reinstated,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_canonical_civil_dates() {
        assert!(civil_date("2024-02-29").is_ok());
        for invalid in [
            "2025-02-29",
            "2026-2-01",
            "0000-01-01",
            "2026-04-31",
            "today",
        ] {
            assert_eq!(civil_date(invalid), Err(ValidationError::InvalidDate));
        }
    }

    #[test]
    fn ranges_include_boundaries_and_reject_reverse_order() {
        let start = civil_date("2025-01-01").unwrap();
        let end = civil_date("2025-12-31").unwrap();
        let range = DateRange::new(start, end).unwrap();
        assert!(range.contains(start));
        assert!(range.contains(end));
        assert!(range.overlaps(DateRange::new(end, end).unwrap()));
        assert!(!range.contains(civil_date("2026-01-01").unwrap()));
        assert_eq!(
            DateRange::new(end, start),
            Err(ValidationError::InvalidRange)
        );
    }

    #[test]
    fn quantities_preserve_zero_and_prevent_overflow() {
        let zero = Quantity::from_milliunits(0).unwrap();
        let half = Quantity::from_milliunits(500).unwrap();
        assert_ne!(Some(zero), None);
        assert_eq!(
            half.checked_add(half).unwrap().milliunits(),
            Quantity::SCALE
        );
        assert!(Quantity::from_milliunits(-1).is_err());
        assert!(Quantity::from_milliunits(i64::MAX)
            .unwrap()
            .checked_add(half)
            .is_none());
    }

    #[test]
    fn money_never_adds_different_units() {
        let usd = Money::new(15000, "USD", 2).unwrap();
        assert_eq!(usd.checked_add(&usd).unwrap().minor_units(), 30000);
        assert!(usd
            .checked_add(&Money::new(100, "EUR", 2).unwrap())
            .is_none());
        assert!(usd
            .checked_add(&Money::new(100, "USD", 3).unwrap())
            .is_none());
        assert!(Money::new(-1, "USD", 2).is_err());
        assert!(Money::new(0, "usd", 2).is_err());
        assert!(Money::new(0, "USD", 5).is_err());
    }

    #[test]
    fn certification_accepts_unknown_expiry_but_not_lifetime_with_expiry() {
        let mut cert = Certification {
            title: "Example".into(),
            provider: None,
            kind: CertificationKind::Renewable,
            issued_on: Some(civil_date("2025-01-01").unwrap()),
            expires_on: None,
        };
        assert!(cert.validate().is_ok());
        cert.expires_on = Some(civil_date("2024-01-01").unwrap());
        assert!(cert.validate().is_err());
        cert.expires_on = Some(civil_date("2028-01-01").unwrap());
        cert.kind = CertificationKind::Lifetime;
        assert_eq!(cert.validate(), Err(ValidationError::InvalidExpiry));
    }

    #[test]
    fn requirements_do_not_infer_missing_values() {
        let mut requirements = ProgramRequirements {
            cycle_months: None,
            credit_unit: None,
            cycle_minimum: None,
            annual_minimum: None,
            annual_period: AnnualPeriod::Unknown,
            fee_cadence: FeeCadence::Unknown,
            fee: None,
        };
        assert!(requirements.validate().is_ok());
        requirements.cycle_minimum = Some(Quantity::from_milliunits(0).unwrap());
        assert!(requirements.validate().is_err());
        requirements.credit_unit = Some("CPE".into());
        assert!(requirements.validate().is_ok());
    }

    #[test]
    fn activity_rejects_reversed_dates_without_requiring_unknown_fields() {
        let mut activity = Activity {
            title: "Example".into(),
            provider: None,
            kind: ActivityKind::Training,
            status: ActivityStatus::Unknown,
            started_on: None,
            completed_on: None,
            hours: None,
            official_credit: None,
            claimed_credit: None,
        };
        assert!(activity.validate().is_ok());
        activity.started_on = Some(civil_date("2026-03-01").unwrap());
        activity.completed_on = Some(civil_date("2026-02-01").unwrap());
        assert!(activity.validate().is_err());
    }
}
