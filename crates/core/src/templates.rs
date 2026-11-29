use crate::domain::{civil_date, Money};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;
use url::Url;

mod policy;
pub use policy::{ProviderPolicy, RenewalAnchor, TemplateOrigin};

pub const SCHEMA_VERSION: u32 = 2;
pub const MAX_PACK_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_TEMPLATES: usize = 500;
const MAX_VALUE: i64 = 1_000_000_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateError(pub String);

impl fmt::Display for TemplateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TemplateError {}

fn require(condition: bool, message: &str) -> Result<(), TemplateError> {
    if condition {
        Ok(())
    } else {
        Err(TemplateError(message.into()))
    }
}

fn text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn quantity(value: Option<i64>) -> bool {
    value.is_none_or(|n| (0..=MAX_VALUE).contains(&n))
}

fn date(value: Option<&str>) -> bool {
    value.is_none_or(|value| civil_date(value).is_ok())
}

pub fn valid_https_url(value: &str) -> bool {
    text(value, 2048)
        && Url::parse(value).is_ok_and(|url| {
            url.scheme() == "https"
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.port().is_none()
        })
}

pub fn valid_template_id(id: &str) -> bool {
    (3..=120).contains(&id.len())
        && id.split('.').count() >= 2
        && id.split('.').all(|part| {
            !part.is_empty()
                && part.as_bytes()[0].is_ascii_lowercase()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !part.ends_with('-')
        })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub url: String,
    pub verified_on: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CertificationKind {
    Renewable,
    FixedExpiry,
    Lifetime,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeeCadence {
    Unknown,
    None,
    Annual,
    PerCycle,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnualPeriod {
    Unknown,
    CalendarYear,
    Anniversary,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fee {
    pub minor_units: i64,
    pub currency: String,
    pub exponent: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Requirements {
    pub cycle_months: Option<u32>,
    pub credit_unit: Option<String>,
    pub cycle_minimum_milli: Option<i64>,
    pub annual_minimum_milli: Option<i64>,
    pub annual_period: AnnualPeriod,
    pub fee_cadence: FeeCadence,
    pub fee: Option<Fee>,
}

impl Requirements {
    fn validate(&self) -> Result<(), TemplateError> {
        require(
            self.cycle_months.is_none_or(|n| (1..=1200).contains(&n)),
            "Invalid cycle length",
        )?;
        require(
            quantity(self.cycle_minimum_milli) && quantity(self.annual_minimum_milli),
            "Invalid credit quantity",
        )?;
        require(
            self.credit_unit.as_deref().is_none_or(|s| text(s, 120)),
            "Invalid credit unit",
        )?;
        require(
            self.credit_unit.is_some()
                || (self.cycle_minimum_milli.is_none() && self.annual_minimum_milli.is_none()),
            "Credit unit required",
        )?;
        require(
            self.fee_cadence != FeeCadence::None || self.fee.is_none(),
            "Fee conflicts with cadence",
        )?;
        if let Some(fee) = &self.fee {
            require(
                quantity(Some(fee.minor_units))
                    && Money::new(fee.minor_units, &fee.currency, fee.exponent).is_ok(),
                "Invalid fee",
            )?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum TemplateData {
    Certification {
        kind: CertificationKind,
        requirements: Option<Requirements>,
    },
    Activity {
        kind: ActivityKind,
        category: Option<String>,
        hours_milli: Option<i64>,
        official_credit_milli: Option<i64>,
        credit_unit: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Template {
    pub id: String,
    pub revision: u32,
    pub title: String,
    pub provider: Option<String>,
    pub effective_on: Option<String>,
    pub sources: Vec<Source>,
    pub description: Option<String>,
    pub data: TemplateData,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<ProviderPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derived_from: Option<TemplateOrigin>,
}

impl Template {
    pub fn validate(&self) -> Result<(), TemplateError> {
        if let Some(policy) = &self.policy {
            require(
                matches!(
                    &self.data,
                    TemplateData::Certification {
                        kind: CertificationKind::Renewable,
                        ..
                    }
                ),
                "Policy requires renewable certification",
            )?;
            policy.validate()?;
        }
        if let Some(origin) = &self.derived_from {
            require(
                valid_template_id(&origin.id) && origin.revision > 0 && origin.id != self.id,
                "Invalid template origin",
            )?;
        }
        require(
            valid_template_id(&self.id) && self.revision > 0,
            "Invalid template identity",
        )?;
        require(
            text(&self.title, 120) && self.provider.as_deref().is_none_or(|s| text(s, 120)),
            "Invalid title or provider",
        )?;
        require(date(self.effective_on.as_deref()), "Invalid effective date")?;
        require(
            self.description.as_deref().is_none_or(|s| text(s, 4000)),
            "Invalid description",
        )?;
        require(
            self.sources.len() <= 16
                && self.sources.iter().all(|source| {
                    valid_https_url(&source.url) && date(source.verified_on.as_deref())
                }),
            "Invalid source metadata",
        )?;
        match &self.data {
            TemplateData::Certification { kind, requirements } => {
                require(
                    *kind == CertificationKind::Renewable || requirements.is_none(),
                    "Renewal requirements need a renewable certification",
                )?;
                if let Some(requirements) = requirements {
                    requirements.validate()?;
                }
            }
            TemplateData::Activity {
                category,
                hours_milli,
                official_credit_milli,
                credit_unit,
                ..
            } => {
                require(
                    category.as_deref().is_none_or(|s| text(s, 120)),
                    "Invalid category",
                )?;
                require(
                    quantity(*hours_milli) && quantity(*official_credit_milli),
                    "Invalid activity quantity",
                )?;
                require(
                    credit_unit.as_deref().is_none_or(|s| text(s, 120)),
                    "Invalid credit unit",
                )?;
                require(
                    official_credit_milli.is_none() || credit_unit.is_some(),
                    "Credit unit required",
                )?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "policy::WirePack")]
pub struct TemplatePack {
    pub schema_version: u32,
    pub templates: Vec<Template>,
}

impl TemplatePack {
    pub fn validate(&self) -> Result<(), TemplateError> {
        require(
            self.schema_version == SCHEMA_VERSION,
            "Unsupported template schema",
        )?;
        require(
            !self.templates.is_empty() && self.templates.len() <= MAX_TEMPLATES,
            "Invalid template count",
        )?;
        let mut seen = HashSet::new();
        for template in &self.templates {
            template.validate()?;
            require(
                seen.insert((&template.id, template.revision)),
                "Duplicate template revision",
            )?;
        }
        Ok(())
    }

    pub fn from_json(bytes: &[u8]) -> Result<Self, TemplateError> {
        require(
            bytes.len() <= MAX_PACK_BYTES,
            "Template pack exceeds size limit",
        )?;
        let pack: Self =
            serde_json::from_slice(bytes).map_err(|error| TemplateError(error.to_string()))?;
        pack.validate()?;
        Ok(pack)
    }

    pub fn to_json(&self) -> Result<Vec<u8>, TemplateError> {
        self.validate()?;
        let bytes =
            serde_json::to_vec_pretty(self).map_err(|error| TemplateError(error.to_string()))?;
        require(
            bytes.len() <= MAX_PACK_BYTES,
            "Template pack exceeds size limit",
        )?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &[u8] = include_bytes!("../../../templates/examples/example-pack.json");

    #[test]
    fn example_round_trip_preserves_zero_and_unknown() {
        let pack = TemplatePack::from_json(EXAMPLE).unwrap();
        assert_eq!(
            TemplatePack::from_json(&pack.to_json().unwrap()).unwrap(),
            pack
        );
        assert!(matches!(
            &pack.templates[1].data,
            TemplateData::Activity {
                hours_milli: Some(0),
                official_credit_milli: None,
                ..
            }
        ));
    }

    #[test]
    fn rejects_versions_duplicates_and_oversize() {
        let mut pack = TemplatePack::from_json(EXAMPLE).unwrap();
        pack.templates.push(pack.templates[0].clone());
        assert!(pack.validate().is_err());
        pack.templates.pop();
        pack.schema_version = 3;
        assert!(pack.validate().is_err());
        assert!(TemplatePack::from_json(&vec![b' '; MAX_PACK_BYTES + 1]).is_err());
    }

    #[test]
    fn rejects_unknown_fields_and_private_record_fields() {
        let mut value: serde_json::Value = serde_json::from_slice(EXAMPLE).unwrap();
        value["templates"][0]["credential_id"] = "private".into();
        assert!(TemplatePack::from_json(&serde_json::to_vec(&value).unwrap()).is_err());
        value["templates"][0]
            .as_object_mut()
            .unwrap()
            .remove("credential_id");
        value["templates"][1]["data"]["completed_on"] = "2025-01-01".into();
        assert!(TemplatePack::from_json(&serde_json::to_vec(&value).unwrap()).is_err());
    }

    #[test]
    fn rejects_invalid_values_and_sources() {
        let mut pack = TemplatePack::from_json(EXAMPLE).unwrap();
        pack.templates[0].id = "../outside".into();
        assert!(pack.validate().is_err());
        pack.templates[0].id = "custom.example".into();
        pack.templates[0].effective_on = Some("2025-02-29".into());
        assert!(pack.validate().is_err());
        pack.templates[0].effective_on = None;
        for url in [
            "http://example.org",
            "javascript:alert(1)",
            "https://user@example.org",
        ] {
            pack.templates[0].sources = vec![Source {
                url: url.into(),
                verified_on: None,
            }];
            assert!(pack.validate().is_err());
        }
        pack.templates[0].sources.clear();
        if let TemplateData::Certification {
            requirements: Some(req),
            ..
        } = &mut pack.templates[0].data
        {
            req.cycle_minimum_milli = Some(-1);
        }
        assert!(pack.validate().is_err());
    }
}
