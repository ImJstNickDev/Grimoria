use super::*;
use crate::platform::game::hp::DamageProvenance;
use grimoria_compendium::hit_points::{Applicability, Defense, DefenseKind};
use sqlx::types::Json;

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct DamageReference {
    pub(super) target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) qualifier: Option<String>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Defenses {
    #[serde(default)]
    immunities: Vec<DamageReference>,
    #[serde(default)]
    resistances: Vec<DamageReference>,
    #[serde(default)]
    vulnerabilities: Vec<DamageReference>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) snapshot_complete: bool,
}

impl Defenses {
    pub(super) fn with_immunities(immunities: Vec<DamageReference>) -> Self {
        Self {
            immunities,
            snapshot_complete: true,
            ..Self::default()
        }
    }

    fn references(&self) -> [(DefenseKind, &[DamageReference]); 3] {
        [
            (DefenseKind::Immunity, &self.immunities),
            (DefenseKind::Resistance, &self.resistances),
            (DefenseKind::Vulnerability, &self.vulnerabilities),
        ]
    }

    fn resolve(&self, provenance: Option<&DamageProvenance>, complete: bool) -> Vec<Defense> {
        self.references()
            .into_iter()
            .flat_map(|(kind, references)| {
                references.iter().filter_map(move |reference| {
                    let key = reference
                        .target
                        .strip_prefix("damage-type.")?
                        .rsplit('.')
                        .next()?;
                    let damage_type = key.strip_prefix("damagetype-").unwrap_or(key);
                    let damage_type = serde_json::from_value(json!(damage_type)).ok()?;
                    let applies = match reference.qualifier.as_deref() {
                        Some(qualifier) => {
                            provenance.and_then(|source| source.applies_to(qualifier))
                        }
                        None => complete.then_some(true),
                    };
                    Some(Defense {
                        kind,
                        damage_type: Some(damage_type),
                        applicability: match applies {
                            Some(true) => Applicability::Applies,
                            Some(false) => Applicability::DoesNotApply,
                            None => Applicability::Unknown,
                        },
                    })
                })
            })
            .collect()
    }
}

impl Active {
    fn requires_defense_source(&self) -> bool {
        self.object.is_none()
            && !self.profile.defenses.snapshot_complete
            && self
                .profile
                .defenses
                .references()
                .into_iter()
                .any(|(_, entries)| {
                    entries
                        .iter()
                        .any(|entry| entry.target.starts_with("damage-type."))
                })
    }

    async fn pinned_defenses(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        character: Uuid,
    ) -> Result<Option<Defenses>> {
        let source: Option<Json<Defenses>> = sqlx::query_scalar(
            "SELECT COALESCE(e.entry #> '{data,statBlock,defenses}', '{}'::jsonb)
             FROM grimoria.catalog_references pin
             JOIN grimoria.catalog_entries e USING(release_id,entry_id,revision)
             JOIN grimoria.catalog_releases r ON r.id=pin.release_id
             WHERE pin.campaign_id=$1 AND pin.character_id=$2
               AND (pin.release_id,pin.entry_id,pin.revision)=($3,$4,$5)
               AND (r.pack_id,r.version)=($6,$7) AND e.kind='creature'
               AND (r.campaign_id IS NULL OR r.campaign_id=$1)",
        )
        .bind(campaign)
        .bind(character)
        .bind(self.release)
        .bind(&self.form.entry_id)
        .bind(self.form.revision)
        .bind(&self.form.pack_id)
        .bind(&self.form.pack_version)
        .fetch_optional(&mut **tx)
        .await?;
        Ok(source.map(|Json(mut defenses)| {
            defenses.snapshot_complete = true;
            defenses
        }))
    }

    pub(super) fn projected_defenses(&self) -> Vec<Defense> {
        self.profile
            .defenses
            .resolve(None, !self.requires_defense_source())
    }

    pub(in crate::platform::game) async fn damage_defenses(
        &self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        character: Uuid,
        provenance: Option<&DamageProvenance>,
    ) -> Result<Vec<Defense>> {
        if !self.requires_defense_source() {
            return Ok(self.profile.defenses.resolve(provenance, true));
        }
        // Older form snapshots kept the damage type alone. Recover the exact
        // recorded revision before it can affect damage to the character.
        Ok(match self.pinned_defenses(tx, campaign, character).await? {
            Some(defenses) => defenses.resolve(provenance, true),
            // An unresolved defense is relevant only when it could change the
            // damage. The normal hit-point resolver asks for the final amount.
            None => self.profile.defenses.resolve(None, false),
        })
    }
}

pub(in crate::platform) async fn hydrate_defenses_for_projection(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    state: &mut Value,
) -> Result<()> {
    if let Some(mut active) = Active::effective(state.get("transformation"))?
        && active.requires_defense_source()
        && let Some(defenses) = active.pinned_defenses(tx, campaign, character).await?
    {
        active.profile.defenses = defenses;
        state["transformation"] = json!(active);
    }
    Ok(())
}
