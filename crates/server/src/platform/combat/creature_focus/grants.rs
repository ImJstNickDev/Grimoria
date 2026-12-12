//! Exact creature grants, resolved without making an otherwise hidden spell navigable.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::combat) enum GrantKind {
    LairClairvoyance,
    FlamingSphere,
}

impl GrantKind {
    fn profile_key(self) -> &'static str {
        match self {
            Self::LairClairvoyance => "lairClairvoyance",
            Self::FlamingSphere => "flamingSphere",
        }
    }

    fn spell_edition(self) -> &'static str {
        match self {
            Self::LairClairvoyance => "2024",
            Self::FlamingSphere => "2014",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::platform::combat) struct DirectGrant {
    spell: Target,
}

impl DirectGrant {
    pub(in crate::platform::combat) fn valid(&self) -> bool {
        self.spell.target.starts_with("spell.")
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::platform::combat) struct Target {
    pub(in crate::platform::combat) target: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Origin {
    kind: GrantKind,
    provider: Reference,
    authority: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) lair: Option<super::lair::Witness>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::combat) struct GrantIdentity {
    pub concentration_id: Uuid,
    pub spell: EntryRef,
    pub release_id: Uuid,
    pub edition: String,
    pub provider: Reference,
}

pub(in crate::platform::combat) struct ResolvedCast {
    pub spell: EntryRef,
    pub release_id: Uuid,
    pub name: String,
    pub edition: String,
    pub data: Value,
    pub intermediate: Option<Reference>,
    origin: Origin,
}

#[derive(sqlx::FromRow)]
struct SelectedSpell {
    spell_entry: String,
    spell_release: Uuid,
    spell_pack: String,
    spell_version: String,
    spell_revision: i32,
    spell_name: String,
    edition: String,
    data: Value,
    source_entry: Option<String>,
    source_release: Option<Uuid>,
    source_revision: Option<i32>,
}

pub(in crate::platform::combat) async fn resolve(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    member: &Value,
    kind: GrantKind,
    recharge_id: Option<&str>,
) -> Result<ResolvedCast> {
    if !context.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let provider = action_profile(member)?.ok_or_else(Problem::missing)?;
    options::require_module_tx(tx, context.campaign, "compendium").await?;
    let selected: SelectedSpell = sqlx::query_as(include_str!("grants.sql"))
        .bind(context.campaign)
        .bind(context.actor.account_id)
        .bind(provider.release_id)
        .bind(&provider.entry_id)
        .bind(provider.revision)
        .bind(kind.profile_key())
        .bind(kind == GrantKind::LairClairvoyance)
        .bind(kind.spell_edition())
        .bind(recharge_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(Problem::missing)?;
    let intermediate = match (
        selected.source_entry,
        selected.source_release,
        selected.source_revision,
    ) {
        (Some(entry_id), Some(release_id), Some(revision)) => Some(Reference {
            release_id,
            entry_id,
            revision,
        }),
        (None, None, None) => None,
        _ => return Err(Problem::internal()),
    };
    Ok(ResolvedCast {
        spell: EntryRef {
            entry_id: selected.spell_entry,
            pack_id: selected.spell_pack,
            pack_version: selected.spell_version,
            revision: selected.spell_revision,
        },
        release_id: selected.spell_release,
        name: selected.spell_name,
        edition: selected.edition,
        data: selected.data,
        intermediate,
        origin: Origin {
            kind,
            provider,
            authority: uid(member, "id").ok_or_else(Problem::missing)?,
            lair: None,
        },
    })
}

pub(in crate::platform::combat) async fn begin(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participants: &mut [Value],
    participant: Uuid,
    selected: ResolvedCast,
    expected: Option<Uuid>,
    confirm_replacement: bool,
) -> Result<GrantIdentity> {
    if !context.actor.is_dm {
        return Err(Problem::forbidden());
    }
    if selected.origin.authority != participant {
        return Err(Problem::missing());
    }
    let index = creature_index(participants, participant)?;
    let member = &participants[index];
    let previous = replacement(member, expected, confirm_replacement)?;
    if incapacitated(member)?
        || !suppression::present(member)
        || game::transformation::blocks_casting(member)?
    {
        return Err(Problem::conflict(
            "La creatura non può lanciare l’incantesimo della fonte.",
        ));
    }
    let data = &selected.data;
    let level = data["level"]
        .as_u64()
        .and_then(|value| u8::try_from(value).ok())
        .ok_or_else(Problem::internal)?;
    let (duration, concentration) = grimoria_compendium::magic::duration_at(data, level);
    let rounds = game::concentration::rounds(duration)
        .filter(|rounds| *rounds > 0)
        .ok_or_else(|| Problem::conflict("La fonte non definisce una durata di concentrazione."))?;
    if !concentration || !matches!(selected.edition.as_str(), "2014" | "2024") {
        return Err(Problem::conflict(
            "La fonte non qualifica questo lancio a concentrazione.",
        ));
    }
    if selected.origin.kind == GrantKind::FlamingSphere {
        if !suppression::positions(member)?.is_empty() {
            return Err(Problem::conflict(
                "La soppressione magica impedisce il lancio della sfera.",
            ));
        }
        if data["castingTime"]["unit"] != "action" || data["castingTime"]["amount"] != 1 {
            return Err(Problem::conflict(
                "La fonte non qualifica un lancio con una singola azione.",
            ));
        }
        rules::payment(
            tx,
            context,
            &mut participants[index],
            "action",
            None,
            true,
            rules::PaymentPurpose::Cast,
        )
        .await?;
    }
    let identity = GrantIdentity {
        concentration_id: Uuid::new_v4(),
        spell: selected.spell.clone(),
        release_id: selected.release_id,
        edition: selected.edition.clone(),
        provider: selected.origin.provider.clone(),
    };
    let state = Focus {
        id: identity.concentration_id,
        source: Source::Spell {
            spell: selected.spell,
            release: selected.release_id,
            school: data["school"].as_str().map(str::to_owned),
            grant: Some(selected.origin),
        },
        name: selected.name,
        edition: selected.edition,
        effect_requires_consent: false,
        duration: Some(Duration::new(
            context.encounter,
            participant,
            None,
            Anchor::ActivatorReturn,
            rounds,
        )),
    };
    super::begin(tx, context, participants, participant, previous, state)
        .await?
        .ok_or_else(|| Problem::conflict("La creatura non può iniziare a concentrarsi."))?;
    Ok(identity)
}

pub(in crate::platform::combat) fn active(
    member: &Value,
    id: Uuid,
    kind: GrantKind,
) -> Result<GrantIdentity> {
    let state = super::active(member, id)?;
    let Source::Spell {
        spell,
        release,
        grant: Some(origin),
        ..
    } = state.source
    else {
        return Err(Problem::missing());
    };
    if origin.kind != kind || uid(member, "id") != Some(origin.authority) {
        return Err(Problem::missing());
    }
    Ok(GrantIdentity {
        concentration_id: id,
        spell,
        release_id: release,
        edition: state.edition,
        provider: origin.provider,
    })
}
