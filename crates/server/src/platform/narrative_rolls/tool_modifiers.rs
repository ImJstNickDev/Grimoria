use super::*;

pub(super) async fn options(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    crate::platform::options::require_module_tx(&mut tx, campaign, "compendium").await?;
    let tools = builder::tool_options(&mut tx, campaign, actor.account_id).await?;
    tx.commit().await?;
    Ok(Json(json!({"tools":tools})))
}

pub(super) fn extra_bonus(check: ProficiencyRank, tool: ProficiencyRank, proficiency: f64) -> f64 {
    check.max(tool).bonus(proficiency) - check.bonus(proficiency)
}

pub(super) async fn revised_rule(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    account: Uuid,
    report: &Value,
) -> Result<bool> {
    match report["originRules"].as_str() {
        Some("2014" | "historical") => Ok(false),
        Some("2024") => Ok(true),
        _ => Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM grimoria.catalog_visible_entries($1,$2,false)
             WHERE pack_id='official.phb-2024' AND entry_id='rule.phb-2024.booksection-section-63c-65c-65d'
               AND kind='rule')",
        ).bind(campaign).bind(account).fetch_one(&mut **tx).await?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_proficiency_supplies_at_most_the_missing_bonus() {
        use ProficiencyRank::{Expertise, Half, None, Proficient};
        for (check, tool, extra) in [
            (None, Proficient, 5.0),
            (Half, Proficient, 3.0),
            (Proficient, Proficient, 0.0),
            (Expertise, Proficient, 0.0),
            (Proficient, Expertise, 5.0),
            (Expertise, Expertise, 0.0),
        ] {
            assert_eq!(extra_bonus(check, tool, 5.0), extra);
        }
    }
}
