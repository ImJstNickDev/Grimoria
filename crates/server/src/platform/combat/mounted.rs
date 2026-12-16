//! A recorded table position relates two participants in one active encounter.
use super::{model::*, *};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Attestation {
    rider_id: Uuid,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    mount_id: Option<Uuid>,
}

fn can_be_mounted_member(stored: &Stored, participant: Uuid) -> bool {
    stored.enc.participant(participant).is_ok_and(|member| {
        !stored.is_object(participant) && member["dead"] != true && suppression::present(member)
    })
}

pub(super) fn mount_of(stored: &Stored, rider: Uuid) -> Option<Uuid> {
    let mount = *stored.enc.mounted.get(&rider)?;
    (can_be_mounted_member(stored, rider) && can_be_mounted_member(stored, mount)).then_some(mount)
}

pub(super) fn reconcile(stored: &mut Stored) {
    let invalid = stored
        .enc
        .mounted
        .keys()
        .copied()
        .filter(|rider| mount_of(stored, *rider).is_none())
        .collect::<Vec<_>>();
    for rider in invalid {
        stored.enc.mounted.remove(&rider);
    }
}

pub(super) fn attest(stored: &mut Stored, scope: &Scope<'_>, value: Value) -> Result<Value> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let Attestation { rider_id, mount_id } = decode(value)?;
    stored.enc.participant(rider_id)?;
    if let Some(mount) = mount_id {
        if !can_be_mounted_member(stored, rider_id) || !can_be_mounted_member(stored, mount) {
            return Err(Problem::missing());
        }
        let mut current = Some(mount);
        let mut seen = BTreeSet::from([rider_id]);
        while let Some(next) = current {
            if !seen.insert(next) {
                return Err(Problem::bad(
                    "Scegli una cavalcatura distinta e disponibile.",
                ));
            }
            current = mount_of(stored, next);
        }
        stored.enc.mounted.insert(rider_id, mount);
    } else {
        stored.enc.mounted.remove(&rider_id);
    }
    Ok(json!({"riderId":rider_id,"mountId":mount_id}))
}
