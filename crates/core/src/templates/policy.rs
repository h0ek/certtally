use super::{
    quantity, require, text, Fee, Money, Template, TemplateError, TemplatePack, SCHEMA_VERSION,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateOrigin {
    pub id: String,
    pub revision: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeeScope {
    Unknown,
    Credential,
    Membership,
    Conditional,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenewalAnchor {
    Unknown,
    PreviousExpiry,
    CompletionDate,
    CalendarPeriod,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteKind {
    Credits,
    Exam,
    HigherCredential,
    Course,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeeOption {
    pub condition: String,
    pub amount: Fee,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenewalRoute {
    pub kind: RouteKind,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderPolicy {
    pub fee_scope: FeeScope,
    pub renewal_anchor: RenewalAnchor,
    pub fee_options: Vec<FeeOption>,
    pub routes: Vec<RenewalRoute>,
    pub notes: Vec<String>,
}

impl ProviderPolicy {
    pub(super) fn validate(&self) -> Result<(), TemplateError> {
        require(
            self.fee_options.len() <= 16 && self.routes.len() <= 16 && self.notes.len() <= 16,
            "Too many policy entries",
        )?;
        require(
            self.fee_scope != FeeScope::None || self.fee_options.is_empty(),
            "Fee options conflict with no fee",
        )?;
        for option in &self.fee_options {
            let fee = &option.amount;
            require(
                text(&option.condition, 500)
                    && quantity(Some(fee.minor_units))
                    && Money::new(fee.minor_units, &fee.currency, fee.exponent).is_ok(),
                "Invalid fee option",
            )?;
        }
        require(
            self.routes
                .iter()
                .all(|route| text(&route.description, 1000)),
            "Invalid renewal route",
        )?;
        require(
            self.notes.iter().all(|note| text(note, 1000)),
            "Invalid policy note",
        )?;
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WirePack {
    schema_version: u32,
    templates: Vec<Template>,
}

impl TryFrom<WirePack> for TemplatePack {
    type Error = TemplateError;

    fn try_from(wire: WirePack) -> Result<Self, Self::Error> {
        if wire.schema_version == 1 {
            require(
                wire.templates
                    .iter()
                    .all(|t| t.policy.is_none() && t.derived_from.is_none()),
                "Version 2 required for policy or provenance",
            )?;
        } else {
            require(
                wire.schema_version == SCHEMA_VERSION,
                "Unsupported template schema",
            )?;
        }
        Ok(Self {
            schema_version: SCHEMA_VERSION,
            templates: wire.templates,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::TemplatePack;
    const PRESETS: &[u8] =
        include_bytes!("../../../../templates/certifications/provider-starter-pack.json");

    #[test]
    fn provider_pack_round_trip() {
        let pack = TemplatePack::from_json(PRESETS).unwrap();
        assert!(pack
            .templates
            .iter()
            .all(|t| t.policy.is_some() && !t.sources.is_empty()));
        assert_eq!(
            TemplatePack::from_json(&pack.to_json().unwrap()).unwrap(),
            pack
        );
    }

    #[test]
    fn policy_requires_version_two() {
        let mut pack = TemplatePack::from_json(PRESETS).unwrap();
        pack.schema_version = 1;
        assert!(pack.validate().is_err());
        assert!(TemplatePack::from_json(&serde_json::to_vec(&pack).unwrap()).is_err());
        let legacy = include_bytes!("../../../../templates/examples/example-pack.json");
        let upgraded = TemplatePack::from_json(legacy).unwrap();
        assert_eq!(upgraded.schema_version, super::SCHEMA_VERSION);
    }

    #[test]
    fn rejects_bad_policy_and_origin() {
        let mut pack = TemplatePack::from_json(PRESETS).unwrap();
        let template = &mut pack.templates[0];
        template.policy.as_mut().unwrap().notes.push(String::new());
        assert!(template.validate().is_err());
        template.policy.as_mut().unwrap().notes.pop();
        template.derived_from = Some(super::TemplateOrigin {
            id: template.id.clone(),
            revision: 1,
        });
        assert!(template.validate().is_err());
    }
}
