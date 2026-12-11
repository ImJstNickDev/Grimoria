//! The declared number of recipients applies to the cast across its responses.

use super::*;

pub(super) struct Budget {
    maximum: usize,
    accepted: Vec<(String, Uuid)>,
}

impl Budget {
    pub(super) async fn read(
        tx: &mut Tx<'_>,
        id: Uuid,
        cast: &consequences::Cast,
    ) -> Result<Option<Self>> {
        let Some(maximum) = cast.recipient_cap() else {
            return Ok(None);
        };
        let accepted = sqlx::query_as(
            "SELECT target_kind,target_id FROM grimoria.magic_hit_point_results WHERE cast_id=$1
             UNION SELECT 'character',character_id FROM grimoria.magic_cast_effects WHERE cast_id=$1
             UNION SELECT 'creature',participant_id FROM grimoria.magic_cast_creature_effects WHERE cast_id=$1",
        )
        .bind(id)
        .fetch_all(&mut **tx)
        .await?;
        Ok(Some(Self { maximum, accepted }))
    }

    pub(super) fn permits(budget: Option<&Self>, kind: &str, id: Uuid) -> bool {
        budget.is_none_or(|budget| {
            budget.accepted.len() < budget.maximum
                || budget
                    .accepted
                    .iter()
                    .any(|(target_kind, target_id)| target_kind == kind && *target_id == id)
        })
    }

    pub(super) fn require(budget: Option<&Self>, kind: &str, id: Uuid) -> Result<()> {
        if !Self::permits(budget, kind, id) {
            return Err(Problem::conflict(
                "Il lancio ha già raggiunto il numero massimo di destinatari.",
            ));
        }
        Ok(())
    }
}
