use super::{Agent, ConnectionTo, DriverError, SessionId, models};
use driver_api::{PermissionCatalog, permissions};
use serde_json::{Value, json};
pub(super) fn catalog(state: &Value) -> PermissionCatalog {
    if state.pointer("/_meta/x.ai~1sessionDetail").is_some() {
        return permissions::grok();
    }
    if let Some(mode) = mode_config(state) {
        let modes = mode["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| {
                let id = row["value"].as_str()?;
                Some(driver_api::permissions::PermissionMode {
                    id: id.into(),
                    label: row["name"].as_str().unwrap_or(id).into(),
                    description: row["description"].as_str().unwrap_or_default().into(),
                    dangerous: permissions::is_dangerous_mode_id(id)
                        || (mode["id"] == "autopilot" && id == "on"),
                })
            })
            .collect();
        return PermissionCatalog {
            modes,
            default_mode_id: supervised_default(mode)
                .or_else(|| mode["currentValue"].as_str())
                .map(Into::into),
        };
    }
    let native = permissions::acp(state);
    if native.modes.is_empty() {
        PermissionCatalog::new(
            "configured",
            &[(
                "configured",
                "permissionPicker.mode.configured",
                "permissionPicker.description.configured",
                false,
            )],
        )
    } else {
        native
    }
}
pub(super) async fn select(
    connection: &ConnectionTo<Agent>,
    state: &Value,
    id: &SessionId,
    mode: Option<&str>,
) -> Result<Value, DriverError> {
    let mut updated = state.clone();
    if let Some(config) = mode_config(state) {
        // Kiro's modes select workflows; autopilot is the actual permission
        // control. Default to supervised, independently of its CLI default.
        let mode = mode.or_else(|| supervised_default(config));
        if let Some(mode) = mode {
            catalog(state).validate(Some(mode))?;
            let confirmed = models::raw(
                connection,
                "session/set_config_option",
                json!({"sessionId":id,"configId":config["id"],"value":mode}),
            )
            .await?;
            updated = super::session_state::merge(&updated, &confirmed);
            if mode_config(&updated).and_then(|v| v["currentValue"].as_str()) != Some(mode) {
                return Err(DriverError::Protocol(
                    "backendText.permissionModeUnconfirmed".into(),
                ));
            }
        }
        return Ok(updated);
    }
    // Cursor's agent/plan/ask are work modes, not approval policies.
    if mode.is_none()
        && state["modes"]["availableModes"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| row["id"] == "agent"))
    {
        return Ok(updated);
    }
    let mode = mode.unwrap_or_else(|| {
        if state.pointer("/_meta/x.ai~1sessionDetail").is_some() {
            "ask"
        } else if state["modes"]["availableModes"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|r| r["id"] == "default"))
        {
            "default"
        } else {
            "configured"
        }
    });
    catalog(state).validate(Some(mode))?;
    if state.pointer("/_meta/x.ai~1sessionDetail").is_some() {
        // Grok accepts these flags on new/load; they are added before either request.
        return Ok(updated);
    }
    if mode != "configured" {
        models::raw(
            connection,
            "session/set_mode",
            json!({"sessionId":id,"modeId":mode}),
        )
        .await?;
        updated["modes"]["currentModeId"] = json!(mode);
    }
    Ok(updated)
}
pub(super) fn meta(params: &mut Value, mode: Option<&str>) {
    if let Some(mode) = mode.filter(|m| ["ask", "auto", "always-approve"].contains(m)) {
        params["_meta"] = json!({"yoloMode":mode=="always-approve","autoMode":mode=="auto"});
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn minimax_code_starts_in_ask_instead_of_its_auto_policy() {
        // Shape reported by MiniMax Code 0.8.5 for `session/new`.
        let state = json!({
            "modes":{"currentModeId":"default","availableModes":[{"id":"default","name":"Default"},{"id":"plan","name":"Plan"}]},
            "configOptions":[
                {"type":"select","id":"permissionMode","category":"_permission","currentValue":"auto","options":[
                    {"value":"default","name":"Ask"},{"value":"auto","name":"Auto"},{"value":"bypassPermissions","name":"Full access"}
                ]},
                {"type":"select","id":"model","category":"model","currentValue":"minimax/MiniMax-M3#thinking","options":[]}
            ]
        });
        let catalog = catalog(&state);
        assert_eq!(catalog.default_mode_id.as_deref(), Some("default"));
        let ids: Vec<_> = catalog
            .modes
            .iter()
            .map(|m| (m.id.as_str(), m.dangerous))
            .collect();
        assert_eq!(
            ids,
            [
                ("default", false),
                ("auto", false),
                ("bypassPermissions", true)
            ]
        );
        // Plan is a work mode, not an approval policy.
        assert!(catalog.validate(Some("plan")).is_err());
        assert_eq!(catalog.analysis_mode().unwrap().as_deref(), Some("default"));
        assert_eq!(catalog.review_mode().as_deref(), Some("bypassPermissions"));
    }
    #[test]
    fn kiro_uses_supervised_autopilot_policy_instead_of_workflow_modes() {
        let state = json!({"configOptions":[
            {"id":"mode","type":"select","currentValue":"vibe","options":[{"value":"vibe","name":"Default"}]},
            {"id":"autopilot","type":"select","currentValue":"on","options":[{"value":"on","name":"Autopilot"},{"value":"off","name":"Supervised"}]}
        ]});
        let catalog = catalog(&state);
        assert_eq!(catalog.default_mode_id.as_deref(), Some("off"));
        assert!(catalog.modes[0].dangerous);
        assert!(!catalog.modes[1].dangerous);
        assert!(catalog.validate(Some("vibe")).is_err());
        assert_eq!(catalog.analysis_mode().unwrap().as_deref(), Some("off"));
        assert_eq!(catalog.review_mode().as_deref(), Some("on"));
    }
    #[test]
    fn grok_modes_are_not_confused_with_reasoning_modes() {
        let state = json!({"_meta":{"x.ai/sessionDetail":{}},"configOptions":[{"id":"reasoning_effort","category":"thought_level"}]});
        let modes = catalog(&state);
        assert_eq!(modes.default_mode_id.as_deref(), Some("ask"));
        assert!(modes.validate(Some("xhigh")).is_err());
        let mut p = json!({});
        meta(&mut p, Some("always-approve"));
        assert_eq!(p["_meta"], json!({"yoloMode":true,"autoMode":false}));
        meta(&mut p, Some("ask"));
        assert_eq!(p["_meta"], json!({"yoloMode":false,"autoMode":false}));
    }
    #[test]
    fn kimi_labels_preserve_native_ids_and_mark_auto_as_never_ask() {
        let mut modes = catalog(&json!({"modes":{"currentModeId":"yolo","availableModes":[
            {"id":"default"},{"id":"plan"},{"id":"auto"},{"id":"yolo"}
        ]}}));
        kimi_labels(&mut modes);
        assert_eq!(modes.default_mode_id.as_deref(), Some("yolo"));
        assert_eq!(
            modes
                .modes
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            vec!["default", "yolo", "plan", "auto"]
        );
        assert_eq!(modes.modes[1].label, "permissionPicker.mode.onRequest");
        assert!(!modes.modes[1].dangerous);
        assert_eq!(modes.modes[3].label, "permissionPicker.mode.bypass");
        assert!(modes.modes[3].dangerous);
        assert_eq!(modes.review_mode().as_deref(), Some("auto"));
    }
    #[test]
    fn codebuddy_config_modes_preserve_native_ids_and_default() {
        let state = json!({"configOptions":[{"id":"mode","type":"select","currentValue":"default","options":[
            {"value":"default","name":"Default"},{"value":"fullAccess","name":"Full Access"}
        ]}]});
        let c = catalog(&state);
        assert_eq!(c.default_mode_id.as_deref(), Some("default"));
        assert!(c.modes[1].dangerous);
        assert!(c.validate(Some("plan")).is_err());
    }
    #[test]
    fn full_access_ids_are_dangerous_on_both_native_mode_channels() {
        for id in [
            "danger-full-access",
            "yolo",
            "fullAccess",
            "bypassPermissions",
        ] {
            let config = catalog(
                &json!({"configOptions":[{"id":"mode","type":"select","currentValue":"default","options":[
                    {"value":"default","name":"Default"},{"value":id,"name":id}
                ]}]}),
            );
            assert!(config.modes[1].dangerous, "{id} via configOptions");
            let modes = catalog(
                &json!({"modes":{"currentModeId":"default","availableModes":[
                    {"id":"default"},{"id":id}
                ]}}),
            );
            assert!(modes.modes[1].dangerous, "{id} via availableModes");
            assert_eq!(modes.review_mode().as_deref(), Some(id));
        }
    }
    #[test]
    fn missing_native_modes_only_offers_configured_rules() {
        let modes = catalog(&json!({}));
        assert_eq!(modes.modes.len(), 1);
        assert!(modes.validate(Some("yolo")).is_err());
    }
}

// Kimi 0.42's ACP labels lag behind its CLI permission semantics. Keep the
// native IDs: yolo means Ask When Needed; auto means Never Ask.
pub(super) fn kimi_labels(catalog: &mut PermissionCatalog) {
    for mode in &mut catalog.modes {
        let (label, description, dangerous) = match mode.id.as_str() {
            "default" => (
                "permissionPicker.mode.ask",
                "permissionPicker.description.kimiDefault",
                false,
            ),
            "yolo" => (
                "permissionPicker.mode.onRequest",
                "permissionPicker.description.kimiYolo",
                false,
            ),
            "auto" => (
                "permissionPicker.mode.bypass",
                "permissionPicker.description.kimiAuto",
                true,
            ),
            "plan" => (
                "permissionPicker.mode.plan",
                "permissionPicker.description.kimiPlan",
                false,
            ),
            _ => continue,
        };
        mode.label = label.into();
        mode.description = description.into();
        mode.dangerous = dangerous;
    }
    catalog.modes.sort_by_key(|mode| match mode.id.as_str() {
        "default" => 0,
        "yolo" => 1,
        "plan" => 2,
        "auto" => 3,
        _ => 4,
    });
}

pub(super) fn cursor_catalog() -> PermissionCatalog {
    PermissionCatalog::new(
        "default",
        &[
            (
                "default",
                "permissionPicker.mode.ask",
                "permissionPicker.description.cursorDefault",
                false,
            ),
            (
                "full-access",
                "permissionPicker.mode.bypass",
                "permissionPicker.description.cursorFullAccess",
                true,
            ),
        ],
    )
}

pub(super) fn cursor_launch_args(args: &mut Vec<String>, force: bool) {
    args.retain(|arg| !matches!(arg.as_str(), "--force" | "-f" | "--yolo" | "--auto-review"));
    if !args.iter().any(|arg| arg == "--disable-auto-update") {
        args.insert(0, "--disable-auto-update".into());
    }
    if force {
        args.insert(0, "--force".into());
    }
}

#[cfg(test)]
mod cursor_tests {
    use super::*;
    #[test]
    fn switching_back_removes_all_approval_overrides_without_changing_acp() {
        let mut args = vec!["--yolo".into(), "acp".into(), "--auto-review".into()];
        cursor_launch_args(&mut args, true);
        assert_eq!(args, vec!["--force", "--disable-auto-update", "acp"]);
        cursor_launch_args(&mut args, false);
        assert_eq!(args, vec!["--disable-auto-update", "acp"]);
    }
    #[test]
    fn approval_catalog_does_not_offer_work_modes_or_unverified_auto_review() {
        let catalog = cursor_catalog();
        assert_eq!(catalog.default_mode_id.as_deref(), Some("default"));
        assert!(catalog.validate(Some("full-access")).is_ok());
        for mode in ["agent", "plan", "ask", "auto-review"] {
            assert!(catalog.validate(Some(mode)).is_err());
        }
    }
}

/// The approval policy a session starts in when the user has not chosen one:
/// supervised, whatever the CLI itself defaults to. `MiniMax Code` starts new
/// sessions in its risk-based "auto" policy; its "default" is Ask.
fn supervised_default(config: &Value) -> Option<&'static str> {
    match config["id"].as_str()? {
        "autopilot" => Some("off"),
        "permissionMode" => Some("default"),
        _ => None,
    }
}

fn mode_config(state: &Value) -> Option<&Value> {
    let options = state["configOptions"].as_array()?;
    options
        .iter()
        .find(|option| {
            matches!(option["id"].as_str(), Some("autopilot" | "permissionMode"))
                && option["type"] == "select"
        })
        .or_else(|| {
            options
                .iter()
                .find(|option| option["id"] == "mode" && option["type"] == "select")
        })
}
