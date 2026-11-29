use crate::templates::{Template, TemplateData, TemplatePack};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CategoryReference {
    pub label: String,
    pub maximum_milli: Option<i64>,
    pub max_certifications: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderReference {
    pub template_id: String,
    pub revision: u32,
    pub source_url: String,
    pub verified_on: String,
    pub group_a_minimum_milli: Option<i64>,
    pub total_minimum_milli: i64,
    pub categories: Vec<CategoryReference>,
    pub notes: Vec<String>,
}

pub fn reference_for(template: &Template) -> Result<Option<ProviderReference>, String> {
    let mut references: Vec<ProviderReference> = serde_json::from_str(include_str!(
        "../../../templates/rules/provider-reference-v1.json"
    ))
    .map_err(|error| error.to_string())?;
    references.extend(
        serde_json::from_str::<Vec<ProviderReference>>(include_str!(
            "../../../templates/rules/isaca-2027.json"
        ))
        .map_err(|e| e.to_string())?,
    );
    let Some(reference) = references.into_iter().find(|reference| {
        reference.template_id == template.id && reference.revision == template.revision
    }) else {
        return Ok(None);
    };
    let bundled = TemplatePack::from_json(include_bytes!(
        "../../../templates/certifications/provider-starter-pack.json"
    ))
    .map_err(|error| error.to_string())?;
    if !bundled.templates.iter().any(|known| known == template) {
        return Ok(None);
    }
    if !matches!(&template.data, TemplateData::Certification { requirements: Some(r), .. } if r.credit_unit.as_deref() == Some("CPE") && r.cycle_minimum_milli == Some(reference.total_minimum_milli))
    {
        return Err("Provider reference does not match the saved template.".into());
    }
    Ok(Some(reference))
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct GroupProgress {
    pub group_a_milli: i64,
    pub group_b_milli: i64,
    pub other_milli: i64,
    pub minimum_a_milli: i64,
    pub minimum_total_milli: i64,
    pub status: &'static str,
}

pub fn group_progress(
    reference: &ProviderReference,
    a: i64,
    b: i64,
    other: i64,
) -> Option<GroupProgress> {
    let minimum_a = reference.group_a_minimum_milli?;
    let meets = a >= minimum_a && a.saturating_add(b) >= reference.total_minimum_milli;
    Some(GroupProgress {
        group_a_milli: a,
        group_b_milli: b,
        other_milli: other,
        minimum_a_milli: minimum_a,
        minimum_total_milli: reference.total_minimum_milli,
        status: if meets {
            "recorded_group_targets_met"
        } else if other > 0 {
            "classification_needed"
        } else {
            "group_targets_incomplete"
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_reference_requires_exact_snapshot() {
        let pack = TemplatePack::from_json(include_bytes!(
            "../../../templates/certifications/provider-starter-pack.json"
        ))
        .unwrap();
        let mut template = pack
            .templates
            .into_iter()
            .find(|t| t.id == "isc2.cissp")
            .unwrap();
        let reference = reference_for(&template).unwrap().unwrap();
        assert_eq!(reference.group_a_minimum_milli, Some(90_000));
        template.title.push_str(" modified");
        assert!(reference_for(&template).unwrap().is_none());
    }

    #[test]
    fn group_targets_require_classified_credits_and_minimum_a() {
        let pack = TemplatePack::from_json(include_bytes!(
            "../../../templates/certifications/provider-starter-pack.json"
        ))
        .unwrap();
        let template = pack
            .templates
            .iter()
            .find(|t| t.id == "isc2.cissp")
            .unwrap();
        let reference = reference_for(template).unwrap().unwrap();
        assert_eq!(
            group_progress(&reference, 89_000, 31_000, 0)
                .unwrap()
                .status,
            "group_targets_incomplete"
        );
        assert_eq!(
            group_progress(&reference, 90_000, 29_000, 1000)
                .unwrap()
                .status,
            "classification_needed"
        );
        assert_eq!(
            group_progress(&reference, 90_000, 30_000, 0)
                .unwrap()
                .status,
            "recorded_group_targets_met"
        );
        assert_eq!(
            group_progress(&reference, 120_000, 0, 0).unwrap().status,
            "recorded_group_targets_met"
        );
    }
}
