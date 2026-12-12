#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_resets_turn_pools_and_preserves_encounter_capacity() {
        let mut economy = Economy::default();
        economy.pools.push(Pool {
            id: "surge".into(),
            kind: Kind::Capacity,
            label: "Capacità".into(),
            maximum: 2,
            source: None,
            restrictions: vec![],
            reset: Reset::Encounter,
        });
        economy.used.extend([
            ("reaction".into(), 1),
            ("action".into(), 1),
            ("surge".into(), 1),
        ]);
        assert_eq!(economy.used.get("reaction"), Some(&1));
        economy.reset_start();
        assert_eq!(economy.used.get("reaction"), None);
        assert_eq!(economy.used.get("action"), None);
        assert_eq!(economy.used.get("surge"), Some(&1));
    }

    #[test]
    fn rejoined_creature_keeps_only_manual_capacity_and_loses_previous_dash() {
        let mut economy = Economy::default();
        for (id, reset) in [
            ("ward", Reset::Manual),
            ("surge", Reset::Encounter),
            ("legendary", Reset::StartTurn),
        ] {
            economy.pools.push(Pool {
                id: id.into(),
                kind: Kind::Capacity,
                label: id.into(),
                maximum: 2,
                source: None,
                restrictions: vec![],
                reset,
            });
        }
        economy.used.extend([
            ("ward".into(), 1),
            ("surge".into(), 1),
            ("legendary".into(), 1),
            ("movement".into(), 15),
        ]);
        economy.dash.insert("action".into(), 1);
        economy.reset_encounter();
        assert_eq!(economy.pools.len(), 3);
        assert_eq!(economy.used, BTreeMap::from([("ward".into(), 1)]));
        assert!(economy.dash.is_empty());
    }

    #[test]
    fn resolved_speed_restrictions_and_sources_are_independent() {
        let economy = Economy::default();
        let mut tags = Tags::default();
        tags.slow = true;
        let pools = economy.resolve(20, &tags, None, false);
        assert_eq!(
            pools
                .iter()
                .find(|pool| pool.id == "movement")
                .unwrap()
                .maximum,
            20
        );
        assert_eq!(
            pools
                .iter()
                .find(|pool| pool.id == "reaction")
                .unwrap()
                .maximum,
            0
        );
        assert_eq!(
            pools
                .iter()
                .find(|pool| pool.id == "action")
                .unwrap()
                .maximum,
            1
        );
        assert!(pools.iter().all(|pool| pool.id != "haste"));
    }

    fn action_window<'a>(tags: &'a Tags, surge: Option<&'a Surge>) -> Window<'a> {
        Window {
            running: true,
            own_turn: true,
            playable: true,
            revised_movement: false,
            speed: 30,
            speed_without_effects: 30,
            movement_speeds: None,
            can_hover: false,
            movement_has_notes: false,
            tags,
            surge,
            bonus_options: &[],
        }
    }

    fn spend_action(pool_id: &str, choice: Option<&str>) -> Movement {
        Movement {
            participant_id: Uuid::nil(),
            pool_id: pool_id.into(),
            operation: Operation::Spend,
            amount: 1,
            reason: None,
            confirm: true,
            choice: choice.map(str::to_owned),
            movement_mode: None,
            dash_mode: None,
        }
    }

    #[test]
    fn haste_spends_remain_at_the_table_and_never_pay_for_casting() {
        let tags = Tags {
            haste: Some(Edition::Revised),
            ..Tags::default()
        };
        let window = action_window(&tags, None);
        let mut economy = Economy::default();
        let receipt = Uuid::new_v4();

        assert_eq!(spend_action("haste", None).recordable_pool(), None);
        for commit in [false, true] {
            assert!(
                economy
                    .payment(
                        Uuid::nil(),
                        "haste",
                        None,
                        2,
                        &window,
                        commit,
                        PaymentPurpose::Cast
                    )
                    .is_err()
            );
        }
        economy
            .apply(spend_action("haste", Some("dash")), &window, false)
            .unwrap();
        assert_eq!(economy.used.get("haste"), Some(&1));

        // Even a receipt inserted by an older writer could not authorize this pool.
        economy.record_payment("haste", Some(receipt), 2);
        for commit in [false, true] {
            assert!(
                economy
                    .payment(
                        Uuid::nil(),
                        "haste",
                        Some(receipt),
                        2,
                        &window,
                        commit,
                        PaymentPurpose::Cast
                    )
                    .is_err()
            );
        }
    }

    #[test]
    fn haste_accepts_only_the_physical_options_from_the_active_edition() {
        let classic = Tags {
            haste: Some(Edition::Classic),
            ..Tags::default()
        };
        let revised = Tags {
            haste: Some(Edition::Revised),
            ..Tags::default()
        };
        for (tags, allowed, denied) in [
            (
                &classic,
                ["weaponAttackOnce", "useObject"],
                ["attackOnce", "utilize"],
            ),
            (
                &revised,
                ["attackOnce", "utilize"],
                ["weaponAttackOnce", "useObject"],
            ),
        ] {
            let window = action_window(tags, None);
            let mut economy = Economy::default();
            for choice in denied.into_iter().chain(["cast"]) {
                assert!(
                    economy
                        .apply(spend_action("haste", Some(choice)), &window, false)
                        .is_err()
                );
            }
            for choice in allowed {
                let (detail, _) = economy
                    .apply(spend_action("haste", Some(choice)), &window, false)
                    .unwrap();
                assert_eq!(detail["choice"], choice);
                assert!(
                    economy
                        .apply(spend_action("haste", Some(choice)), &window, false)
                        .is_err()
                );
                economy.reset_start();
            }
        }
        let mut economy = Economy::default();
        economy
            .apply(
                spend_action("haste", Some("useObject")),
                &action_window(&classic, None),
                false,
            )
            .unwrap();
        assert!(
            economy
                .apply(
                    spend_action("haste", Some("utilize")),
                    &action_window(&revised, None),
                    false
                )
                .is_err()
        );
    }

    #[test]
    fn historical_and_current_haste_share_the_action_already_spent_this_turn() {
        let legacy = Tags {
            haste: Some(Edition::Classic),
            ..Tags::default()
        };
        let declared = Tags {
            additional_actions: vec![
                crate::platform::game::effects::combat::AdditionalActionGrant {
                    pool: "effect-action:composed".into(),
                    spend_key: "haste".into(),
                    choices: vec![AdditionalActionChoice::Utilize],
                },
            ],
            ..Tags::default()
        };
        let old = (&legacy, "haste", "useObject");
        let new = (&declared, "effect-action:composed", "utilize");
        for (first, survivor) in [(old, new), (new, old)] {
            let mut economy = Economy::default();
            economy
                .apply(
                    spend_action(first.1, Some(first.2)),
                    &action_window(first.0, None),
                    false,
                )
                .unwrap();
            let window = action_window(survivor.0, None);
            let use_surviving = || spend_action(survivor.1, Some(survivor.2));
            assert!(economy.apply(use_surviving(), &window, false).is_err());
            economy.reset_start();
            assert!(economy.apply(use_surviving(), &window, false).is_ok());
        }
    }

    #[test]
    fn declared_action_tracks_an_allowed_use_per_participant_and_keeps_spend_on_removal() {
        use crate::platform::game::effects::combat::AdditionalActionGrant;

        let first = "effect-action:first";
        let second = "effect-action:second";
        let spend_key = format!("{EFFECT_ACTION_SPEND_PREFIX}fixture");
        let tags = |pool: &str| Tags {
            additional_actions: vec![AdditionalActionGrant {
                pool: pool.into(),
                spend_key: spend_key.clone(),
                choices: vec![AdditionalActionChoice::Dodge, AdditionalActionChoice::Dash],
            }],
            ..Tags::default()
        };
        let first_tags = tags(first);
        let second_tags = tags(second);
        let window = action_window(&first_tags, None);
        let mut actor = Economy::default();
        let other_actor = Economy::default();
        let pool = |pools: Vec<Pool>, id: &str| pools.into_iter().find(|row| row.id == id).unwrap();
        assert_eq!(spend_action(first, Some("dodge")).recordable_pool(), None);
        assert!(
            actor
                .payment(
                    Uuid::nil(),
                    first,
                    None,
                    1,
                    &window,
                    false,
                    PaymentPurpose::Cast
                )
                .is_err()
        );
        assert!(
            actor
                .apply(spend_action(first, None), &window, false)
                .is_err()
        );
        assert!(
            actor
                .apply(spend_action(first, Some("attackOnce")), &window, false)
                .is_err()
        );
        let mut off_turn = action_window(&first_tags, None);
        off_turn.own_turn = false;
        assert!(
            actor
                .apply(spend_action(first, Some("dodge")), &off_turn, true)
                .is_err()
        );
        let (detail, _) = actor
            .apply(spend_action(first, Some("dodge")), &window, false)
            .unwrap();
        assert_eq!(detail["choice"], "dodge");
        assert_eq!(detail["after"], 1);
        assert!(!detail.to_string().contains(&spend_key));
        assert!(
            actor
                .apply(spend_action(first, Some("dash")), &window, false)
                .is_err()
        );
        assert!(other_actor.can_spend(
            &pool(other_actor.resolve(30, &first_tags, None, false), first),
            &window
        ));

        let mut slow = Tags::default();
        slow.slow = true;
        let after_end = actor.resolve(30, &slow, None, false);
        assert!(after_end.iter().all(|row| row.id != first));
        assert_eq!(pool(after_end, "bonusAction").maximum, 0);
        let replacement = action_window(&second_tags, None);
        assert!(
            actor
                .apply(spend_action(second, Some("dodge")), &replacement, false)
                .is_err()
        );
        actor.reset_start();
        actor
            .apply(spend_action(second, Some("dash")), &replacement, false)
            .unwrap();
        assert_eq!(
            pool(actor.resolve(30, &second_tags, None, false), "movement").maximum,
            60
        );
    }

    #[test]
    fn slow_respects_the_action_category_across_extra_pools() {
        let slow = Tags {
            slow: true,
            ..Tags::default()
        };
        let both = Tags {
            slow: true,
            haste: Some(Edition::Revised),
            ..Tags::default()
        };
        let surge = Surge {
            maximum: 1,
            ..Surge::default()
        };
        let window = action_window(&both, Some(&surge));
        let mut economy = Economy::default();

        economy
            .apply(spend_action("haste", Some("dash")), &window, false)
            .unwrap();
        let expired = action_window(&slow, None);
        let bonus = spend_action("bonusAction", None);
        for current in [&window, &expired] {
            let (preview, _) = economy
                .payment(
                    Uuid::nil(),
                    "bonusAction",
                    None,
                    2,
                    current,
                    false,
                    PaymentPurpose::Cast,
                )
                .unwrap();
            assert_eq!(preview["available"], false);
        }
        assert!(economy.apply(bonus, &window, false).is_err());

        economy.reset_start();
        economy
            .apply(spend_action("bonusAction", None), &window, false)
            .unwrap();
        for pool in ["action", "haste", "actionSurge"] {
            assert!(
                economy
                    .apply(spend_action(pool, None), &window, false)
                    .is_err()
            );
        }
    }

    #[test]
    fn slow_distinguishes_current_custom_spends_from_their_persistent_balance() {
        let tags = Tags {
            slow: true,
            ..Tags::default()
        };
        let window = action_window(&tags, None);
        let mut economy = Economy::default();
        let mut custom = Pool::core("extra", Kind::Action, "Azione del tavolo", 2);
        custom.reset = Reset::Encounter;
        economy.pools.push(custom);

        economy
            .apply(spend_action("extra", None), &window, false)
            .unwrap();
        let mut participant = json!({});
        economy.store(&mut participant);
        let mut economy = Economy::read(&participant).unwrap();
        assert!(!economy.bonus_available(&window));
        economy.reset_start();
        assert!(economy.bonus_available(&window));
        assert_eq!(economy.used.get("extra"), Some(&1));
        economy
            .apply(spend_action("bonusAction", None), &window, false)
            .unwrap();
        assert!(
            economy
                .apply(spend_action("extra", None), &window, false)
                .is_err()
        );
    }

    #[test]
    fn an_ability_uses_its_own_pool_and_can_claim_a_recorded_payment_once() {
        let tags = Tags::default();
        let window = Window {
            running: true,
            own_turn: true,
            playable: true,
            revised_movement: false,
            speed: 30,
            speed_without_effects: 30,
            movement_speeds: None,
            can_hover: false,
            movement_has_notes: false,
            tags: &tags,
            surge: None,
            bonus_options: &[],
        };
        let actor = Uuid::new_v4();
        let mut economy = Economy::default();
        for pool in ["action", "bonusAction", "reaction"] {
            let (preview, _) = economy
                .payment(
                    actor,
                    pool,
                    None,
                    2,
                    &window,
                    false,
                    PaymentPurpose::Ability,
                )
                .unwrap();
            assert_eq!(preview["available"], true);
        }
        for pool in ["actionSurge", "movement", "haste"] {
            assert!(
                economy
                    .payment(actor, pool, None, 2, &window, true, PaymentPurpose::Ability)
                    .is_err()
            );
        }
        let receipt = Uuid::new_v4();
        economy.used.insert("action".into(), 1);
        economy.record_payment("action", Some(receipt), 2);
        for (pool, frontier) in [("reaction", 2), ("action", 3)] {
            assert!(
                economy
                    .payment(
                        actor,
                        pool,
                        Some(receipt),
                        frontier,
                        &window,
                        true,
                        PaymentPurpose::Ability
                    )
                    .is_err()
            );
        }
        let (payment, _) = economy
            .payment(
                actor,
                "action",
                Some(receipt),
                2,
                &window,
                true,
                PaymentPurpose::Ability,
            )
            .unwrap();
        assert_eq!(payment["associatedCommandId"], json!(receipt));
        assert_eq!(economy.used.get("action"), Some(&1));
        assert!(
            economy
                .payment(
                    actor,
                    "action",
                    Some(receipt),
                    2,
                    &window,
                    true,
                    PaymentPurpose::Ability
                )
                .is_err()
        );
    }

    #[test]
    fn an_out_of_turn_reaction_stays_spent_until_its_own_start() {
        let mut economy = Economy::default();
        let tags = Tags::default();
        let window = Window {
            running: true,
            own_turn: false,
            playable: true,
            revised_movement: false,
            speed: 30,
            speed_without_effects: 30,
            movement_speeds: None,
            can_hover: false,
            movement_has_notes: false,
            tags: &tags,
            surge: None,
            bonus_options: &[],
        };
        let movement = |pool_id| Movement {
            participant_id: Uuid::nil(),
            pool_id,
            operation: Operation::Spend,
            reason: None,
            amount: 1,
            confirm: false,
            choice: None,
            movement_mode: None,
            dash_mode: None,
        };
        assert!(
            economy
                .apply(movement("action".into()), &window, false)
                .is_err()
        );
        economy
            .apply(movement("reaction".into()), &window, false)
            .unwrap();
        assert!(
            economy
                .apply(movement("reaction".into()), &window, false)
                .is_err()
        );
        economy.reset_start();
        economy
            .apply(movement("reaction".into()), &window, false)
            .unwrap();
    }

    #[test]
    fn a_fly_only_creature_uses_shared_movement_and_has_no_walking_fallback() {
        let mut economy = Economy::default();
        let speeds = BTreeMap::from([(
            MovementMode::Fly,
            Speed {
                base: 60.0,
                current: 60.0,
            },
        )]);
        let tags = Tags::default();
        let window = Window {
            running: true,
            own_turn: true,
            playable: true,
            revised_movement: false,
            speed: 0,
            speed_without_effects: 0,
            movement_speeds: Some(&speeds),
            can_hover: false,
            movement_has_notes: false,
            tags: &tags,
            surge: None,
            bonus_options: &[],
        };
        let spend = |movement_mode| Movement {
            participant_id: Uuid::nil(),
            pool_id: "movement".into(),
            operation: Operation::Spend,
            amount: 40,
            reason: None,
            confirm: false,
            choice: None,
            movement_mode,
            dash_mode: None,
        };
        assert!(economy.apply(spend(None), &window, true).is_err());
        assert!(
            economy
                .apply(spend(Some(MovementMode::Walk)), &window, true)
                .is_err()
        );
        economy
            .apply(spend(Some(MovementMode::Fly)), &window, true)
            .unwrap();
        assert!(
            economy
                .apply(spend(Some(MovementMode::Fly)), &window, true)
                .is_err()
        );
        economy.reset_start();
        assert!(
            economy
                .apply(spend(Some(MovementMode::Fly)), &window, true)
                .is_ok()
        );

        let revised = Tags {
            revised_incapacitated: true,
            ..Tags::default()
        };
        let mut window = Window {
            tags: &revised,
            ..window
        };
        assert_eq!(
            economy.mode_capacity(&window, MovementMode::Fly, 0),
            Some(60)
        );
        assert!(
            economy
                .flight_restriction(&window, MovementMode::Fly)
                .is_some()
        );
        window.can_hover = true;
        assert!(
            economy
                .flight_restriction(&window, MovementMode::Fly)
                .is_none()
        );
        assert_eq!(
            economy.mode_capacity(&window, MovementMode::Fly, 0),
            Some(60)
        );
        economy.dash.insert("action".into(), 1);
        assert_eq!(
            economy.mode_capacity(&window, MovementMode::Fly, 0),
            Some(60)
        );
        assert!(!economy.dash_bonus_at_table(&window));
    }

    #[test]
    fn manual_speed_and_assisted_confirmation_are_distinct() {
        let tags = Tags {
            no_movement: true,
            ..Tags::default()
        };
        let mut economy = Economy::default();
        let window = Window {
            running: true,
            own_turn: true,
            playable: true,
            revised_movement: false,
            speed: 0,
            speed_without_effects: 30,
            movement_speeds: None,
            can_hover: false,
            movement_has_notes: false,
            tags: &tags,
            surge: None,
            bonus_options: &[],
        };
        let walk = |view: Value| {
            view["pools"]
                .as_array()
                .unwrap()
                .iter()
                .find(|pool| pool["id"] == "movement")
                .unwrap()["maximum"]
                .as_u64()
                .unwrap()
        };
        assert_eq!(walk(economy.view(&window)), 0);
        economy.mode = Mode::Manual;
        assert_eq!(walk(economy.view(&window)), 30);
        economy.mode = Mode::Assisted;
        let movement = |confirm| Movement {
            participant_id: Uuid::nil(),
            pool_id: "action".into(),
            operation: Operation::Spend,
            reason: None,
            amount: 1,
            confirm,
            choice: None,
            movement_mode: None,
            dash_mode: None,
        };
        assert!(economy.apply(movement(false), &window, false).is_err());
        economy.apply(movement(true), &window, false).unwrap();
    }

    #[test]
    fn a_bonus_dash_depends_on_a_grant_and_not_its_display_label() {
        let tags = Tags::default();
        let attack_option = [BonusActionOption {
            label: "Attacco al tavolo · Lama dello Scatto".into(),
            capabilities: vec![BonusActionCapability::Attack],
        }];
        let window = Window {
            running: true,
            own_turn: true,
            playable: true,
            revised_movement: false,
            speed: 30,
            speed_without_effects: 30,
            movement_speeds: None,
            can_hover: false,
            movement_has_notes: false,
            tags: &tags,
            surge: None,
            bonus_options: &attack_option,
        };
        let bonus = |view: &Value| {
            view["pools"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == "bonusAction")
                .unwrap()
                .clone()
        };
        let spend = || Movement {
            participant_id: Uuid::nil(),
            pool_id: "bonusAction".into(),
            operation: Operation::Spend,
            amount: 1,
            reason: None,
            confirm: false,
            choice: Some("dash".into()),
            movement_mode: None,
            dash_mode: None,
        };
        let mut economy = Economy::default();
        let before = economy.view(&window);
        assert_eq!(bonus(&before)["canDash"], false);
        assert_eq!(bonus(&before)["options"], json!([attack_option[0].label]));
        assert!(economy.apply(spend(), &window, false).is_err());
        assert_eq!(economy.view(&window), before);

        let granted = [BonusActionOption {
            label: "Movimento rapido".into(),
            capabilities: vec![BonusActionCapability::Dash],
        }];
        let window = Window {
            bonus_options: &granted,
            ..window
        };
        let action = bonus(&economy.view(&window));
        assert_eq!(action["canDash"], true);
        assert_eq!(action["options"], json!(["Movimento rapido"]));
        economy.apply(spend(), &window, false).unwrap();
        let after = economy.view(&window);
        assert_eq!(bonus(&after)["used"], 1);
        let movement = after["pools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "movement")
            .unwrap();
        assert_eq!(movement["maximum"], 60);
    }

    #[test]
    fn revised_dash_choices_keep_known_and_attested_quotas_separate() {
        let speeds = BTreeMap::from([
            (
                MovementMode::Walk,
                Speed {
                    base: 30.0,
                    current: 30.0,
                },
            ),
            (
                MovementMode::Fly,
                Speed {
                    base: 60.0,
                    current: 60.0,
                },
            ),
            (
                MovementMode::Swim,
                Speed {
                    base: 20.0,
                    current: 20.0,
                },
            ),
        ]);
        let tags = Tags::default();
        let options = [BonusActionOption {
            label: "Movimento rapido".into(),
            capabilities: vec![BonusActionCapability::Dash],
        }];
        let window = Window {
            running: true,
            own_turn: true,
            playable: true,
            revised_movement: true,
            speed: 30,
            speed_without_effects: 30,
            movement_speeds: Some(&speeds),
            can_hover: false,
            movement_has_notes: false,
            tags: &tags,
            surge: None,
            bonus_options: &options,
        };
        let spend = |pool, mode, amount, choice| -> Movement {
            serde_json::from_value(json!({"participantId":Uuid::nil(), "poolId":pool,
                "operation":"spend", "amount":amount, "dashMode":mode, "choice":choice}))
            .unwrap()
        };
        let mut economy = Economy::default();
        economy
            .apply(spend("action", "fly", 1, "dash"), &window, false)
            .unwrap();
        assert_eq!(
            economy.mode_capacity(&window, MovementMode::Fly, 30),
            Some(120)
        );
        economy
            .apply(spend("bonusAction", "atTable", 1, "dash"), &window, false)
            .unwrap();
        let flight: Movement =
            serde_json::from_value(json!({"participantId":Uuid::nil(), "poolId":"movement",
            "operation":"spend", "amount":35, "movementMode":"fly"}))
            .unwrap();
        economy.apply(flight, &window, false).unwrap();
        let mut participant = json!({});
        economy.store(&mut participant);
        let mut economy = Economy::read(&participant).unwrap();
        let adjusted = BTreeMap::from([
            (
                MovementMode::Walk,
                Speed {
                    base: 30.0,
                    current: 30.0,
                },
            ),
            (
                MovementMode::Fly,
                Speed {
                    base: 60.0,
                    current: 45.0,
                },
            ),
            (
                MovementMode::Swim,
                Speed {
                    base: 20.0,
                    current: 20.0,
                },
            ),
        ]);
        let window = Window {
            movement_speeds: Some(&adjusted),
            ..window
        };
        let current = economy.view(&window);
        let movement = current["pools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "movement")
            .unwrap();
        assert_eq!(movement["used"], 35);
        assert_eq!(movement["movementModes"][0]["maximum"], 30);
        assert_eq!(movement["movementModes"][1]["remaining"], 55);
        assert_eq!(movement["movementModes"][1]["dashBonusAtTable"], true);
        let correction = || -> Movement {
            serde_json::from_value(json!({"participantId":Uuid::nil(), "poolId":"bonusAction",
            "operation":"restore", "amount":1, "reason":"Correzione"}))
            .unwrap()
        };
        assert!(economy.apply(correction(), &window, false).is_err());
        economy.apply(correction(), &window, true).unwrap();
        assert!(!economy.dash_bonus_at_table(&window));
        economy.reset_start();
        assert_eq!(
            economy.mode_capacity(&window, MovementMode::Fly, 30),
            Some(45)
        );
        assert!(!economy.dash_bonus_at_table(&window));
        let historical = Window {
            revised_movement: false,
            ..window
        };
        assert!(
            economy
                .apply(spend("action", "fly", 1, "dash"), &historical, false)
                .is_err()
        );
        assert!(economy.view(&historical).get("dashModes").is_none());
    }
}

use std::collections::{BTreeMap, BTreeSet};

use grimoria_compendium::{hit_points::Mode, magic::Edition};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::platform::{
    Problem, Result,
    game::{
        BonusActionCapability, BonusActionOption,
        effects::combat::{AdditionalActionChoice, EFFECT_ACTION_SPEND_PREFIX, Tags},
    },
};

use super::super::creature_movement::{Mode as MovementMode, Speed};

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) enum Kind {
    Action,
    BonusAction,
    Reaction,
    Movement,
    Capacity,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) enum Reset {
    StartTurn,
    Encounter,
    Manual,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pool {
    id: String,
    kind: Kind,
    label: String,
    maximum: u32,
    source: Option<String>,
    #[serde(default)]
    restrictions: Vec<String>,
    reset: Reset,
}

impl Pool {
    fn core(id: &str, kind: Kind, label: &str, maximum: u32) -> Self {
        Self {
            id: id.into(),
            kind,
            label: label.into(),
            maximum,
            source: None,
            restrictions: Vec::new(),
            reset: Reset::StartTurn,
        }
    }

    fn view(&self, used: u32, available: bool, configured: bool) -> Value {
        let mut row = json!({"id":self.id,"kind":self.kind,"label":self.label,"used":used,
            "maximum":self.maximum,"remaining":self.maximum.saturating_sub(used),"available":available,
            "source":self.source,"restrictions":self.restrictions});
        if configured {
            row["reset"] = json!(self.reset);
        }
        row
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Economy {
    revision: i32,
    mode: Mode,
    pools: Vec<Pool>,
    used: BTreeMap<String, u32>,
    // Encounter and manual counters retain their total across turns.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    persistent_spends_this_turn: BTreeMap<String, u32>,
    dash: BTreeMap<String, u32>,
    // Positions in the pool's Dash count let corrections remove the most recent choices.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    dash_modes: BTreeMap<String, BTreeMap<u32, DashChoice>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    recorded_payments: BTreeMap<String, (Uuid, i32)>,
}

#[derive(Default)]
pub(super) struct Surge {
    pub maximum: u32,
    pub used: u32,
    pub restrict_magic: bool,
    pub source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Configuration {
    participant_id: Uuid,
    mode: Option<Mode>,
    pools: Option<Vec<Pool>>,
    reason: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Operation {
    Spend,
    Restore,
    Correct,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum UnresolvedDash {
    AtTable,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(untagged)]
enum DashChoice {
    Mode(MovementMode),
    Unresolved(UnresolvedDash),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Movement {
    participant_id: Uuid,
    pool_id: String,
    operation: Operation,
    amount: u32,
    reason: Option<String>,
    #[serde(default)]
    confirm: bool,
    choice: Option<String>,
    movement_mode: Option<MovementMode>,
    dash_mode: Option<DashChoice>,
}

impl Configuration {
    pub fn participant(&self) -> Uuid {
        self.participant_id
    }
}

impl Movement {
    pub fn pool_id(&self) -> &str {
        &self.pool_id
    }

    pub fn recordable_pool(&self) -> Option<&str> {
        (matches!(self.operation, Operation::Spend)
            && self.amount == 1
            && self.choice.is_none()
            && matches!(
                self.pool_id.as_str(),
                "action" | "actionSurge" | "bonusAction" | "reaction"
            ))
        .then_some(&self.pool_id)
    }

    pub fn participant(&self) -> Uuid {
        self.participant_id
    }

    pub fn restores_or_corrects(&self) -> bool {
        !matches!(self.operation, Operation::Spend)
    }
}

pub(super) struct Window<'a> {
    pub running: bool,
    pub own_turn: bool,
    pub playable: bool,
    pub revised_movement: bool,
    pub speed: u32,
    pub speed_without_effects: u32,
    pub movement_speeds: Option<&'a BTreeMap<MovementMode, Speed>>,
    pub can_hover: bool,
    pub movement_has_notes: bool,
    pub tags: &'a Tags,
    pub surge: Option<&'a Surge>,
    pub bonus_options: &'a [BonusActionOption],
}

impl Window<'_> {
    fn spend_key<'a>(&'a self, pool: &'a str) -> &'a str {
        self.tags
            .additional_action(pool)
            .map_or(pool, |action| action.spend_key.as_str())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in super::super) enum PaymentPurpose {
    Ability,
    Help,
    Cast,
    Attack,
}

fn may_take_help_action(window: &Window<'_>) -> bool {
    !window.tags.no_actions && !window.tags.revised_incapacitated
}

impl Economy {
    pub fn read(participant: &Value) -> Result<Self> {
        participant.get("ruleEconomy").map_or_else(
            || Ok(Self::default()),
            |value| serde_json::from_value(value.clone()).map_err(|_| Problem::internal()),
        )
    }

    pub fn store(self, participant: &mut Value) {
        participant["ruleEconomy"] = json!(self);
    }

    pub fn revision(&self) -> i32 {
        self.revision
    }

    pub fn changed(&mut self) {
        self.revision = self.revision.saturating_add(1);
    }

    pub fn reset_start(&mut self) {
        for id in [
            "action",
            "bonusAction",
            "reaction",
            "movement",
            "haste",
            "actionSurge",
        ] {
            self.used.remove(id);
        }
        self.used.retain(|id, _| {
            !id.starts_with(EFFECT_ACTION_SPEND_PREFIX)
                && !self
                    .pools
                    .iter()
                    .any(|pool| pool.id == *id && pool.reset == Reset::StartTurn)
        });
        self.persistent_spends_this_turn.clear();
        self.dash.clear();
        self.dash_modes.clear();
        self.changed();
    }

    pub fn reset_encounter(&mut self) {
        self.reset_start();
        self.used.retain(|id, _| {
            self.pools
                .iter()
                .any(|pool| pool.id == *id && pool.reset == Reset::Manual)
        });
    }

    fn resolve(&self, speed: u32, tags: &Tags, surge: Option<&Surge>, dead: bool) -> Vec<Pool> {
        let active = self.mode != Mode::Manual;
        let available = u32::from(!dead && (!active || !tags.no_actions));
        let reaction = if active && tags.slow { 0 } else { available };
        let movement = if dead || active && tags.no_movement {
            0
        } else {
            let dash = self
                .legacy_dashes()
                .saturating_add(self.dashes_for(MovementMode::Walk));
            speed.saturating_mul(1_u32.saturating_add(dash))
        };
        let mut pools = vec![
            Pool::core("action", Kind::Action, "Azione", available),
            Pool::core("bonusAction", Kind::BonusAction, "Azione bonus", available),
            Pool::core("reaction", Kind::Reaction, "Reazione", reaction),
            Pool::core("movement", Kind::Movement, "Movimento", movement),
        ];
        if active && let Some(edition) = tags.haste {
            let mut haste = Pool::core("haste", Kind::Action, "Azione aggiuntiva", available);
            haste.source = Some("Velocità".into());
            let restriction = match edition {
                Edition::Classic => {
                    "Un attacco con arma, Scatto, Disimpegno, Nascondersi o Usare un Oggetto"
                }
                Edition::Revised => "Un attacco, Scatto, Disimpegno, Nascondersi o Utilizzo",
            };
            haste.restrictions.push(restriction.into());
            pools.push(haste);
        }
        if active {
            pools.extend(tags.additional_actions.iter().map(|action| {
                let mut pool =
                    Pool::core(&action.pool, Kind::Action, "Azione aggiuntiva", available);
                pool.restrictions
                    .push("Solo gli usi previsti dall’effetto".into());
                pool
            }));
        }
        if active && let Some(surge) = surge {
            let spent_this_turn = self.used.get("actionSurge").copied().unwrap_or_default();
            let remaining = surge.maximum.saturating_sub(surge.used);
            let mut pool = Pool::core(
                "actionSurge",
                Kind::Action,
                "Azione Impetuosa",
                available * u32::from(remaining > 0 || spent_this_turn > 0),
            );
            pool.source = Some(format!(
                "{} · {remaining}/{} prima del riposo",
                surge.source, surge.maximum
            ));
            if surge.restrict_magic {
                pool.restrictions.push("Esclude l’azione Magia".into());
            }
            pools.push(pool);
        }
        pools.extend(self.pools.iter().cloned().map(|mut pool| {
            if dead
                || active
                    && ((tags.no_actions && pool.kind != Kind::Movement)
                        || (tags.no_movement && pool.kind == Kind::Movement)
                        || (tags.slow && pool.kind == Kind::Reaction))
            {
                pool.maximum = 0;
            }
            pool
        }));
        if active && tags.slow {
            self.restrict_slow_actions(&mut pools);
        }
        pools
    }

    fn restrict_slow_actions(&self, pools: &mut [Pool]) {
        let used = |id: &str| self.used.get(id).copied().unwrap_or_default() > 0;
        // A spent extra action still counts if its source expired in mid-turn.
        let used_core_action = ["action", "haste", "actionSurge"].into_iter().any(used)
            || self
                .used
                .iter()
                .any(|(id, amount)| id.starts_with(EFFECT_ACTION_SPEND_PREFIX) && *amount > 0);
        let used = |kind, core| {
            core || self.pools.iter().any(|pool| {
                let spends = if pool.reset == Reset::StartTurn {
                    &self.used
                } else {
                    &self.persistent_spends_this_turn
                };
                pool.kind == kind && spends.get(&pool.id).is_some_and(|&amount| amount > 0)
            })
        };
        let action = used(Kind::Action, used_core_action);
        let bonus = used(
            Kind::BonusAction,
            self.used
                .get("bonusAction")
                .is_some_and(|&amount| amount > 0),
        );
        for pool in pools {
            let blocked = match pool.kind {
                Kind::Action => bonus,
                Kind::BonusAction => action,
                _ => continue,
            };
            if blocked {
                pool.maximum = 0;
            }
            pool.restrictions
                .push("Lentezza · azione o azione bonus nello stesso turno".into());
        }
    }

    fn speed(&self, window: &Window<'_>) -> u32 {
        if let Some(speeds) = window.movement_speeds {
            speeds
                .get(&MovementMode::Walk)
                .map_or(0, |speed| self.feet_for_budget(speed))
        } else if self.mode == Mode::Manual {
            window.speed_without_effects
        } else {
            window.speed
        }
    }

    fn feet_for_budget(&self, speed: &Speed) -> u32 {
        if self.mode == Mode::Manual {
            speed.base as u32
        } else {
            speed.current as u32
        }
    }

    fn dash_speed(&self, window: &Window<'_>, mode: MovementMode) -> Option<u32> {
        let speed = window.movement_speeds?.get(&mode)?;
        if !window.playable
            || self.mode != Mode::Manual && window.tags.prone && mode != MovementMode::Walk
        {
            return None;
        }
        Some(if self.mode != Mode::Manual && window.tags.no_movement {
            0
        } else {
            self.feet_for_budget(speed)
        })
    }

    fn mode_capacity(&self, window: &Window<'_>, mode: MovementMode, walking: u32) -> Option<u32> {
        let speed = window.movement_speeds?.get(&mode)?;
        if mode == MovementMode::Walk {
            return Some(walking);
        }
        if !window.playable
            || self.mode != Mode::Manual && (window.tags.no_movement || window.tags.prone)
        {
            return Some(0);
        }
        Some(
            self.feet_for_budget(speed)
                .saturating_mul(1_u32.saturating_add(self.dashes_for(mode))),
        )
    }

    fn legacy_dashes(&self) -> u32 {
        self.dash.iter().fold(0_u32, |total, (pool, count)| {
            let assigned = self
                .dash_modes
                .get(pool)
                .map_or(0, |modes| modes.len() as u32);
            total.saturating_add(count.saturating_sub(assigned))
        })
    }

    fn dashes_for(&self, mode: MovementMode) -> u32 {
        self.dash_modes
            .values()
            .flat_map(BTreeMap::values)
            .filter(|&&saved| matches!(saved, DashChoice::Mode(chosen) if chosen == mode))
            .count() as u32
    }

    fn dash_bonus_at_table(&self, window: &Window<'_>) -> bool {
        window.revised_movement
            && self.mode != Mode::Manual
            && self
                .dash_modes
                .values()
                .flat_map(BTreeMap::values)
                .any(|choice| matches!(choice, DashChoice::Unresolved(UnresolvedDash::AtTable)))
    }

    fn flight_restriction(&self, window: &Window<'_>, mode: MovementMode) -> Option<&'static str> {
        (self.mode != Mode::Manual
            && mode == MovementMode::Fly
            && window.tags.revised_incapacitated
            && !window.can_hover)
            .then_some("Incapacitato · Conferma che una regola permette alla creatura di volare.")
    }

    fn movement_restrictions(&self, window: &Window<'_>) -> Vec<String> {
        let mut restrictions = Vec::new();
        if self.mode != Mode::Manual && window.movement_speeds.is_some() {
            if window.tags.prone && !window.tags.no_movement {
                restrictions.push("Prono · registra il costo per rialzarsi o strisciare.".into());
            }
            if window.movement_has_notes {
                restrictions
                    .push("Conferma al tavolo le condizioni di movimento del profilo.".into());
            }
        }
        restrictions
    }

    fn can_spend(&self, pool: &Pool, window: &Window<'_>) -> bool {
        let requires_turn = matches!(pool.kind, Kind::Action | Kind::BonusAction | Kind::Movement);
        let used = self
            .used
            .get(window.spend_key(&pool.id))
            .copied()
            .unwrap_or_default();
        window.running
            && window.playable
            && (!requires_turn || window.own_turn)
            && used < pool.maximum
    }

    fn can_record_dash(&self, kind: Kind, window: &Window<'_>) -> bool {
        match kind {
            Kind::Action => true,
            Kind::BonusAction => {
                self.mode != Mode::Automatic
                    || window
                        .bonus_options
                        .iter()
                        .any(|option| option.capabilities.contains(&BonusActionCapability::Dash))
            }
            _ => false,
        }
    }

    pub(super) fn record_payment(&mut self, pool: &str, command: Option<Uuid>, frontier: i32) {
        self.recorded_payments.remove(pool);
        if let Some(command) = command {
            self.recorded_payments
                .insert(pool.into(), (command, frontier));
        }
    }

    pub(super) fn attack_replacement_payments(
        &mut self,
        participant_id: Uuid,
        frontier: i32,
        window: &Window<'_>,
    ) -> Result<Vec<Value>> {
        let pools = self.resolve(
            self.speed(window),
            window.tags,
            window.surge,
            !window.playable,
        );
        let mut payments = Vec::new();
        for pool in pools
            .iter()
            .filter(|pool| matches!(pool.id.as_str(), "action" | "actionSurge"))
        {
            let (options, _) = self.payment(
                participant_id,
                &pool.id,
                None,
                frontier,
                window,
                false,
                PaymentPurpose::Attack,
            )?;
            if options["available"] == true || !options["recorded"].is_null() {
                payments.push(json!({"pool":pool.id,"available":options["available"],"recordedActionId":options["recorded"]}));
            }
        }
        Ok(payments)
    }

    pub(super) fn payment(
        &mut self,
        participant_id: Uuid,
        pool: &str,
        recorded: Option<Uuid>,
        frontier: i32,
        window: &Window<'_>,
        spend: bool,
        purpose: PaymentPurpose,
    ) -> Result<(Value, Option<u32>)> {
        if purpose == PaymentPurpose::Help && !may_take_help_action(window) {
            return Err(Problem::conflict(
                "Una condizione impedisce a chi aiuta di compiere azioni.",
            ));
        }
        let valid = match purpose {
            PaymentPurpose::Ability => matches!(pool, "action" | "bonusAction" | "reaction"),
            PaymentPurpose::Help => pool == "action",
            PaymentPurpose::Cast => {
                matches!(pool, "action" | "actionSurge" | "bonusAction" | "reaction")
                    && (pool != "actionSurge"
                        || window.surge.is_some_and(|surge| !surge.restrict_magic))
            }
            PaymentPurpose::Attack => matches!(pool, "action" | "actionSurge"),
        };
        if !valid {
            return Err(Problem::conflict(match purpose {
                PaymentPurpose::Ability => {
                    "Questa disponibilità non consente l’uso della capacità."
                }
                PaymentPurpose::Help => "Aiutare richiede l’azione disponibile.",
                PaymentPurpose::Cast => "Questa disponibilità non consente il lancio.",
                PaymentPurpose::Attack => "Questa disponibilità non consente l’azione di Attacco.",
            }));
        }
        let existing = self
            .recorded_payments
            .get(pool)
            .filter(|(_, turn)| *turn == frontier)
            .filter(|_| self.used.get(pool).copied().unwrap_or_default() > 0)
            .map(|(id, _)| *id);
        let pools = self.resolve(
            self.speed(window),
            window.tags,
            window.surge,
            !window.playable,
        );
        let definition = pools
            .iter()
            .find(|p| p.id == pool)
            .ok_or_else(Problem::missing)?;
        let current = window.running
            && window.playable
            && (pool == "reaction" || window.own_turn)
            && definition.maximum > 0;
        let available = self.can_spend(definition, window);
        if !spend {
            return Ok((
                json!({"available":available,"recorded":existing.filter(|_| current)}),
                None,
            ));
        }
        if let Some(id) = recorded {
            if existing != Some(id) || !current {
                return Err(Problem::conflict(match purpose {
                    PaymentPurpose::Ability => {
                        "L’azione registrata non può più essere associata alla capacità."
                    }
                    PaymentPurpose::Help => {
                        "L’azione registrata non può più essere associata ad Aiutare."
                    }
                    PaymentPurpose::Cast => {
                        "L’azione registrata non può più essere associata al lancio."
                    }
                    PaymentPurpose::Attack => {
                        "L’azione registrata non può più essere associata all’attacco."
                    }
                }));
            }
            self.recorded_payments.remove(pool);
            self.changed();
            return Ok((json!({"poolId":pool,"associatedCommandId":id}), None));
        }
        let result = self.apply(
            Movement {
                participant_id,
                pool_id: pool.into(),
                operation: Operation::Spend,
                amount: 1,
                reason: None,
                confirm: true,
                choice: None,
                movement_mode: None,
                dash_mode: None,
            },
            window,
            false,
        )?;
        self.recorded_payments.remove(pool);
        Ok(result)
    }

    pub(super) fn bonus_available(&self, window: &Window<'_>) -> bool {
        self.resolve(
            self.speed(window),
            window.tags,
            window.surge,
            !window.playable,
        )
        .iter()
        .any(|pool| pool.id == "bonusAction" && self.can_spend(pool, window))
    }

    pub(super) fn spend_ability_bonus(
        &mut self,
        participant_id: Uuid,
        window: &Window<'_>,
    ) -> Result<Value> {
        let (detail, _) = self.apply(
            Movement {
                participant_id,
                pool_id: "bonusAction".into(),
                operation: Operation::Spend,
                amount: 1,
                reason: None,
                confirm: true,
                choice: None,
                movement_mode: None,
                dash_mode: None,
            },
            window,
            false,
        )?;
        Ok(detail)
    }

    pub fn view(&self, window: &Window<'_>) -> Value {
        let dash_bonus_at_table = self.dash_bonus_at_table(window);
        let rows: Vec<_> = self
            .resolve(
                self.speed(window),
                window.tags,
                window.surge,
                !window.playable,
            )
            .iter()
            .map(|pool| {
                let available = self.can_spend(pool, window);
                let mut row = pool.view(
                    self.used.get(window.spend_key(&pool.id)).copied().unwrap_or_default(),
                    available,
                    self.pools.iter().any(|custom| custom.id == pool.id),
                );
                if pool.id == "action" {
                    row["canHelp"] = json!(available && may_take_help_action(window));
                }
                if let Some(choices) = window.tags.action_choices(&pool.id) {
                    row["actionChoices"] = json!(choices);
                    row["canDash"] = json!(choices.contains(&AdditionalActionChoice::Dash));
                } else if matches!(pool.kind, Kind::Action | Kind::BonusAction) {
                    row["canDash"] = json!(self.can_record_dash(pool.kind, window));
                }
                if pool.id == "bonusAction" && !window.bonus_options.is_empty() {
                    let labels: Vec<_> = window.bonus_options.iter().map(|option| &option.label).collect();
                    row["options"] = json!(labels);
                }
                if pool.id == "movement" && let Some(speeds) = window.movement_speeds {
                    let used = self.used.get("movement").copied().unwrap_or_default();
                    let modes: Vec<_> = speeds
                        .keys()
                        .filter_map(|&mode| {
                            let mut scoped = pool.clone();
                            scoped.maximum = self.mode_capacity(window, mode, pool.maximum)?;
                            Some(json!({"mode":mode,"maximum":scoped.maximum,
                                "remaining":scoped.maximum.saturating_sub(used),
                                "dashBonusAtTable":scoped.maximum > 0 && dash_bonus_at_table,"available":self.can_spend(&scoped, window),
                                "restriction":self.flight_restriction(window, mode)}))
                        })
                        .collect();
                    row["movementModes"] = json!(modes);
                    row["restrictions"] = json!(self.movement_restrictions(window));
                }
                row
            })
            .collect();
        let mut restrictions = Vec::new();
        if self.mode != Mode::Manual {
            if window.tags.no_actions {
                restrictions.push("Una condizione impedisce azioni e reazioni.");
            }
            if window.tags.no_movement {
                restrictions.push("Una condizione impedisce il movimento.");
            }
            if window.tags.slow {
                restrictions.push("Lentezza impedisce le reazioni e limita le azioni.");
            }
            if window.tags.prone && !window.tags.no_movement {
                restrictions.push("Prono · registra il costo per rialzarsi o strisciare.");
            }
            if window.movement_speeds.is_some() && dash_bonus_at_table {
                restrictions.push("Scatto · Determina al tavolo la modalità e la quota dello Scatto lasciato in sospeso.");
            }
            if window.tags.revised_incapacitated
                && !window.can_hover
                && window
                    .movement_speeds
                    .is_some_and(|speeds| speeds.contains_key(&MovementMode::Fly))
            {
                restrictions
                    .push("Incapacitato · verifica al tavolo se la creatura resta in aria.");
            }
        }
        let mut view = json!({"revision":self.revision,"canTrack":window.running && window.playable,"mode":self.mode,
            "pools":rows,"restrictions":restrictions});
        if window.revised_movement
            && let Some(speeds) = window.movement_speeds
        {
            let options: Vec<_> = speeds
                .keys()
                .filter_map(|&mode| {
                    Some(json!({"mode":mode,"feet":self.dash_speed(window, mode)?,
                    "restriction":self.flight_restriction(window, mode)}))
                })
                .collect();
            view["dashModes"] = json!(options);
            view["dashRestrictions"] = json!(self.movement_restrictions(window));
        }
        view
    }

    pub fn configure(&mut self, input: Configuration) -> Result<Value> {
        let Configuration {
            participant_id: _,
            mode,
            pools,
            reason,
        } = input;
        let reason = checked_reason(&reason)?;
        if let Some(pools) = pools {
            validate_pools(&pools)?;
            self.used.retain(|id, _| {
                !self.pools.iter().any(|prior| prior.id == *id)
                    || pools.iter().any(|new| new.id == *id)
            });
            self.dash.retain(|id, _| {
                !self.pools.iter().any(|prior| prior.id == *id)
                    || pools.iter().any(|new| new.id == *id)
            });
            self.dash_modes.retain(|id, _| self.dash.contains_key(id));
            self.persistent_spends_this_turn.retain(|id, _| {
                let previous = self.pools.iter().find(|pool| pool.id == *id);
                pools.iter().any(|pool| {
                    pool.id == *id
                        && previous
                            .is_some_and(|old| (old.kind, old.reset) == (pool.kind, pool.reset))
                })
            });
            self.pools = pools;
        }
        if let Some(mode) = mode {
            self.mode = mode;
        }
        self.changed();
        Ok(json!({"reason":reason,"mode":self.mode,"pools":self.pools}))
    }

    pub fn apply(
        &mut self,
        input: Movement,
        window: &Window<'_>,
        dm: bool,
    ) -> Result<(Value, Option<u32>)> {
        if !window.running {
            return Err(Problem::conflict("Il combattimento deve essere in corso."));
        }
        let Movement {
            participant_id: _,
            pool_id,
            operation,
            amount,
            reason,
            confirm,
            choice,
            movement_mode,
            dash_mode,
        } = input;
        if movement_mode.is_some()
            && (pool_id != "movement" || !matches!(operation, Operation::Spend))
        {
            return Err(Problem::bad(
                "La modalità si sceglie quando si registra il movimento.",
            ));
        }
        if let Some(selection) = dash_mode {
            if choice.as_deref() != Some("dash")
                || !matches!(operation, Operation::Spend)
                || amount != 1
            {
                return Err(Problem::bad(
                    "Scegli una modalità per il singolo Scatto registrato.",
                ));
            }
            if !window.revised_movement
                || window.movement_speeds.is_none()
                || matches!(selection, DashChoice::Mode(mode) if self.dash_speed(window, mode).is_none())
            {
                return Err(Problem::conflict(
                    "Questa modalità di Scatto non è disponibile.",
                ));
            }
        }
        let pools = self.resolve(
            self.speed(window),
            window.tags,
            window.surge,
            !window.playable,
        );
        let mut pool = pools
            .into_iter()
            .find(|pool| pool.id == pool_id)
            .ok_or_else(Problem::missing)?;
        let action_choices = window.tags.action_choices(&pool_id);
        // Historical Haste clients could confirm a physical use without specifying its kind.
        if matches!(operation, Operation::Spend)
            && let Some(choices) = action_choices
            && (pool_id != "haste" || choice.is_some())
            && !choices
                .iter()
                .any(|allowed| Some(allowed.key()) == choice.as_deref())
        {
            return Err(Problem::bad(
                "Scegli un uso ammesso per quest’azione aggiuntiva.",
            ));
        }
        let spend_key = window.spend_key(&pool_id);
        if let Some(mode) = movement_mode {
            pool.maximum = self
                .mode_capacity(window, mode, pool.maximum)
                .ok_or_else(|| {
                    Problem::conflict("Questa modalità di movimento non è disponibile.")
                })?;
        }
        if pool_id == "movement" {
            pool.restrictions.extend(self.movement_restrictions(window));
            if let Some(restriction) =
                movement_mode.and_then(|mode| self.flight_restriction(window, mode))
            {
                pool.restrictions.push(restriction.into());
            }
        }
        if let Some(DashChoice::Mode(mode)) = dash_mode {
            pool.restrictions.extend(self.movement_restrictions(window));
            if let Some(restriction) = self.flight_restriction(window, mode) {
                pool.restrictions.push(restriction.into());
            }
        }
        let used = self.used.get(spend_key).copied().unwrap_or_default();
        let reason = if matches!(operation, Operation::Spend) {
            None
        } else {
            if !dm {
                return Err(Problem::forbidden());
            }
            Some(checked_reason(reason.as_deref().unwrap_or_default())?)
        };
        let new = match operation {
            Operation::Spend => {
                if amount == 0
                    || !self.can_spend(&pool, window)
                    || amount > pool.maximum.saturating_sub(used)
                {
                    return Err(Problem::conflict(
                        "La risorsa non è disponibile per questo uso.",
                    ));
                }
                if self.mode != Mode::Manual
                    && (self.mode == Mode::Assisted || !pool.restrictions.is_empty())
                    && !confirm
                {
                    return Err(Problem::conflict(
                        "Conferma l’uso al tavolo e le limitazioni applicabili.",
                    ));
                }
                used + amount
            }
            Operation::Restore if amount > 0 && amount <= used => used - amount,
            Operation::Correct if amount <= 100_000 => amount,
            _ => {
                return Err(Problem::bad(
                    "Quantità non valida per correggere il contatore.",
                ));
            }
        };
        let surge = if pool_id == "actionSurge" {
            let surge = window.surge.ok_or_else(Problem::missing)?;
            let next = surge.used.saturating_sub(used).saturating_add(new);
            if next > surge.maximum || new > 1 {
                return Err(Problem::conflict(
                    "Il limite di Azione Impetuosa è stato raggiunto.",
                ));
            }
            Some(next)
        } else {
            None
        };
        if let Some(choice) = &choice {
            if !matches!(operation, Operation::Spend)
                || !matches!(pool.kind, Kind::Action | Kind::BonusAction)
                || (choice != "dash" && action_choices.is_none())
            {
                return Err(Problem::bad("Scelta di tracciamento non valida."));
            }
            if choice == "dash" {
                if !self.can_record_dash(pool.kind, window) {
                    return Err(Problem::conflict(
                        "Conferma al tavolo una fonte per Scatto come azione bonus.",
                    ));
                }
                let count = self.dash.entry(spend_key.to_owned()).or_default();
                *count += amount;
                if let Some(mode) = dash_mode {
                    self.dash_modes
                        .entry(spend_key.to_owned())
                        .or_default()
                        .insert(*count, mode);
                }
            }
        }
        if let Some(dash) = self.dash.get_mut(spend_key) {
            *dash = (*dash).min(new);
            if let Some(modes) = self.dash_modes.get_mut(spend_key) {
                modes.retain(|&position, _| position <= *dash);
                if modes.is_empty() {
                    self.dash_modes.remove(spend_key);
                }
            }
        }
        if pool.reset != Reset::StartTurn && matches!(pool.kind, Kind::Action | Kind::BonusAction) {
            if matches!(operation, Operation::Spend) {
                *self
                    .persistent_spends_this_turn
                    .entry(pool_id.clone())
                    .or_default() += amount;
            } else if let Some(amount) = self.persistent_spends_this_turn.get_mut(&pool_id) {
                *amount = amount.saturating_sub(used.saturating_sub(new));
                if *amount == 0 {
                    self.persistent_spends_this_turn.remove(&pool_id);
                }
            }
        }
        self.used.insert(spend_key.to_owned(), new);
        self.changed();
        let mut detail = json!({"poolId":pool_id,"before":used,"after":new,"reason":reason});
        if action_choices.is_some()
            && let Some(choice) = choice
        {
            detail["choice"] = json!(choice);
        }
        if let Some(mode) = movement_mode {
            detail["movementMode"] = json!(mode);
        }
        if let Some(mode) = dash_mode {
            detail["dashMode"] = json!(mode);
        }
        if pool_id == "movement" && matches!(operation, Operation::Spend) && confirm {
            detail["movementConfirmedAtTable"] = json!(true);
        }
        Ok((detail, surge))
    }
}

const RESERVED: [&str; 6] = [
    "action",
    "bonusAction",
    "reaction",
    "movement",
    "haste",
    "actionSurge",
];

fn validate_pools(pools: &[Pool]) -> Result<()> {
    let mut ids = BTreeSet::new();
    if pools.len() > 24
        || pools.iter().any(|pool| {
            RESERVED.contains(&pool.id.as_str())
                || !ids.insert(&pool.id)
                || pool.id.is_empty()
                || pool.id.len() > 80
                || !pool
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                || pool.label.trim().is_empty()
                || pool.label.chars().count() > 120
                || !(1..=100_000).contains(&pool.maximum)
                || pool.restrictions.len() > 8
                || pool
                    .restrictions
                    .iter()
                    .any(|rule| rule.trim().is_empty() || rule.chars().count() > 180)
                || pool
                    .source
                    .as_ref()
                    .is_some_and(|source| source.chars().count() > 160)
        })
    {
        return Err(Problem::bad(
            "Contatori, fonti o restrizioni dell’economia non validi.",
        ));
    }
    Ok(())
}

pub(super) fn checked_reason(value: &str) -> Result<&str> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 500 {
        return Err(Problem::bad("Indica un motivo valido per la correzione."));
    }
    Ok(value)
}
