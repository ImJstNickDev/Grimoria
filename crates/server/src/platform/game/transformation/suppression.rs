use super::*;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Suspended {
    form_points: Option<Reserve>,
    temporary: Option<u32>,
}

impl Active {
    pub(super) fn set_suppressed(&mut self, state: &mut Value, suppressed: bool) -> Result<()> {
        if self.suspended() == suppressed {
            return Ok(());
        }
        let current: HitPoints =
            serde_json::from_value(state["hitPoints"].clone()).map_err(|_| Problem::internal())?;
        let reserve = || Reserve {
            current: current.current,
            maximum: current.maximum,
            temporary: self.object.is_some().then_some(current.temporary),
        };
        let points = &mut state["hitPoints"];
        if let Some(saved) = self.suspended.take() {
            if let Some(form) = saved.form_points {
                self.original = Some(reserve());
                points["current"] = json!(form.current);
                points["maximum"] = json!(form.maximum);
                if let Some(temporary) = form.temporary {
                    points["temporary"] = json!(temporary);
                }
            }
            // A pool granted while the original body was present keeps the
            // table's choice. Restoring a form never adds the two pools.
            if current.temporary == 0
                && let Some(previous) = saved.temporary
            {
                points["temporary"] = json!(previous);
                self.owns_temporary = true;
            }
        } else {
            let original = self.original.take();
            if let Some(original) = original {
                points["current"] = json!(original.current);
                points["maximum"] = json!(original.maximum);
                if let Some(temporary) = original.temporary {
                    points["temporary"] = json!(temporary);
                }
            }
            self.suspended = Some(Suspended {
                form_points: original.map(|_| reserve()),
                temporary: self.owns_temporary.then_some(current.temporary),
            });
            if self.owns_temporary {
                points["temporary"] = json!(0);
                self.owns_temporary = false;
            }
        }
        let effective = effects::exhaustion::hit_points(state)?;
        state["hitPoints"]["current"] = json!(effective.current);
        state["transformation"] = json!(self);
        Ok(())
    }
}
