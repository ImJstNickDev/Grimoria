use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Material {
    Vegetable,
    StoneOrCrystal,
    PreciousMetal,
    Gem,
    AdamantineOrMithral,
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MaterialUse {
    FailsSpell,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MaterialDuration {
    id: Material,
    duration_minutes: u32,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Cube {
    base: u16,
    per_higher_slot: u16,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Declaration {
    version: u8,
    cube_feet: Cube,
    materials: Vec<MaterialDuration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_use: Option<MaterialUse>,
}

pub struct Profile {
    pub declaration: Declaration,
    pub range_feet: u16,
    pub base_level: u8,
}

impl Profile {
    pub fn read(data: &Value) -> Option<Self> {
        let declaration: Declaration =
            serde_json::from_value(data.get("createdObject")?.clone()).ok()?;
        let base_level = u8::try_from(data["level"].as_u64()?).ok()?;
        let range_feet = u16::try_from(data.pointer("/range/feet")?.as_u64()?).ok()?;
        let mut unique = BTreeSet::new();
        if declaration.version != 1
            || !(1..=9).contains(&base_level)
            || range_feet == 0
            || data["range"]["kind"] != "distance"
            || data["duration"]["kind"] != "special"
            || data["concentration"] != false
            || declaration.cube_feet.base == 0
            || declaration.materials.is_empty()
            || !declaration
                .materials
                .iter()
                .all(|m| m.duration_minutes != 0 && unique.insert(m.id))
        {
            return None;
        }
        let profile = Self {
            declaration,
            range_feet,
            base_level,
        };
        profile.cube_feet(9)?;
        Some(profile)
    }

    pub fn cube_feet(&self, cast_level: u8) -> Option<u16> {
        if !(self.base_level..=9).contains(&cast_level) {
            return None;
        }
        let cube = &self.declaration.cube_feet;
        cube.base.checked_add(
            cube.per_higher_slot
                .checked_mul(u16::from(cast_level - self.base_level))?,
        )
    }

    pub fn duration(&self, materials: &[Material]) -> Option<u32> {
        let mut selected = BTreeSet::new();
        let mut shortest: Option<u32> = None;
        for id in materials {
            if !selected.insert(id) {
                return None;
            }
            let minutes = self
                .declaration
                .materials
                .iter()
                .find(|m| m.id == *id)?
                .duration_minutes;
            shortest = Some(shortest.map_or(minutes, |previous| previous.min(minutes)));
        }
        shortest
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spell() -> Value {
        json!({
            "level":5, "range":{"kind":"distance","feet":30}, "concentration":false,
            "duration":{"kind":"special","description":"The material determines the duration."},
            "createdObject":{"version":1,"cubeFeet":{"base":5,"perHigherSlot":5},"materials":[
                {"id":"vegetable","durationMinutes":180},
                {"id":"gem","durationMinutes":5},
                {"id":"precious-metal","durationMinutes":10}
            ]}
        })
    }

    #[test]
    fn creation_uses_the_effective_cast_rank_and_shortest_component() {
        let profile = Profile::read(&spell()).unwrap();
        assert_eq!(profile.cube_feet(4), None);
        assert_eq!(profile.cube_feet(5), Some(5));
        assert_eq!(profile.cube_feet(6), Some(10));
        assert_eq!(profile.cube_feet(10), None);
        assert_eq!(profile.duration(&[Material::Vegetable]), Some(180));
        assert_eq!(
            profile.duration(&[Material::PreciousMetal, Material::Vegetable, Material::Gem]),
            Some(5)
        );
        assert_eq!(profile.duration(&[Material::StoneOrCrystal]), None);
        assert_eq!(profile.duration(&[Material::Gem, Material::Gem]), None);
        assert_eq!(profile.duration(&[]), None);
    }

    #[test]
    fn creation_rejects_duplicate_material_profiles_and_cube_overflow() {
        let mut invalid = spell();
        invalid["createdObject"]["materials"][1]["id"] = json!("vegetable");
        assert!(Profile::read(&invalid).is_none());
        let mut invalid = spell();
        invalid["createdObject"]["cubeFeet"]["perHigherSlot"] = json!(65535);
        assert!(Profile::read(&invalid).is_none());
    }
}
