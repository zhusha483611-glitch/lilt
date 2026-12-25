use crate::model::song::Platform;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

const DEFAULT_PLATFORM_ORDER: [Platform; 5] = [
    Platform::Kuwo,
    Platform::Kugou,
    Platform::Migu,
    Platform::Netease,
    Platform::Qq,
];

const ALL_PLATFORMS: [Platform; 5] = [
    Platform::Netease,
    Platform::Qq,
    Platform::Kuwo,
    Platform::Kugou,
    Platform::Migu,
];

const DEFAULT_STAGES: [SourceSwitchStageId; 3] = [
    SourceSwitchStageId::Origin,
    SourceSwitchStageId::FindMusic,
    SourceSwitchStageId::Scripts,
];

const SOURCE_SWITCH_PERSISTENCE_KEY: &str = "source-switch";
const SOURCE_SWITCH_PERSISTENCE_VERSION: u64 = 1;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum SourceSwitchStageId {
    #[serde(rename = "origin")]
    Origin,
    #[serde(rename = "findMusic")]
    FindMusic,
    #[serde(rename = "scripts")]
    Scripts,
}

impl SourceSwitchStageId {
    fn from_value(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "origin" => Some(Self::Origin),
            "findMusic" => Some(Self::FindMusic),
            "scripts" => Some(Self::Scripts),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSwitchStage {
    pub id: SourceSwitchStageId,
    pub enabled: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSwitchSettings {
    pub enabled: bool,
    pub remember_toggle_choices: bool,
    pub stages: Vec<SourceSwitchStage>,
    pub platform_order: Vec<Platform>,
    pub platform_enabled: BTreeMap<String, Value>,
    pub script_order: Vec<String>,
    pub script_enabled: BTreeMap<String, Value>,
}

impl Default for SourceSwitchSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            remember_toggle_choices: true,
            stages: DEFAULT_STAGES
                .into_iter()
                .map(|id| SourceSwitchStage { id, enabled: true })
                .collect(),
            platform_order: DEFAULT_PLATFORM_ORDER.to_vec(),
            platform_enabled: ALL_PLATFORMS
                .into_iter()
                .map(|platform| (platform_name(&platform).to_owned(), Value::Bool(true)))
                .collect(),
            script_order: Vec::new(),
            script_enabled: BTreeMap::new(),
        }
    }
}

impl SourceSwitchSettings {
    pub const PERSISTENCE_KEY: &'static str = SOURCE_SWITCH_PERSISTENCE_KEY;

    pub fn from_persisted(value: &Value) -> Self {
        let value = value.get("state").unwrap_or(value);
        let defaults = Self::default();
        let Some(persisted) = value.as_object() else {
            return defaults;
        };

        let mut settings = defaults;
        if let Some(enabled) = persisted.get("enabled").and_then(Value::as_bool) {
            settings.enabled = enabled;
        }
        if let Some(remember) = persisted
            .get("rememberToggleChoices")
            .and_then(Value::as_bool)
        {
            settings.remember_toggle_choices = remember;
        }
        settings.stages = sanitize_stages(persisted.get("stages"));
        settings.platform_order = sanitize_platform_order(persisted.get("platformOrder"));
        settings.platform_enabled = sanitize_platform_enabled(persisted.get("platformEnabled"));
        settings.script_order = persisted
            .get("scriptOrder")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        settings.script_enabled = persisted
            .get("scriptEnabled")
            .and_then(Value::as_object)
            .map(|items| {
                items
                    .iter()
                    .map(|(id, enabled)| (id.clone(), enabled.clone()))
                    .collect()
            })
            .unwrap_or_default();
        settings
    }

    pub fn to_persisted(&self) -> Value {
        serde_json::json!({
            "state": self,
            "version": SOURCE_SWITCH_PERSISTENCE_VERSION,
        })
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn set_remember_toggle_choices(&mut self, enabled: bool) {
        self.remember_toggle_choices = enabled;
    }

    pub fn set_stage_enabled(&mut self, id: SourceSwitchStageId, enabled: bool) {
        if let Some(stage) = self.stages.iter_mut().find(|stage| stage.id == id) {
            stage.enabled = enabled;
        }
    }

    pub fn move_stage(&mut self, id: SourceSwitchStageId, direction: i8) {
        move_item(&mut self.stages, |stage| stage.id == id, direction);
    }

    pub fn set_platform_enabled(&mut self, platform: Platform, enabled: bool) {
        self.platform_enabled
            .insert(platform_name(&platform).to_owned(), Value::Bool(enabled));
    }

    pub fn move_platform(&mut self, platform: Platform, direction: i8) {
        move_item(
            &mut self.platform_order,
            |item| *item == platform,
            direction,
        );
    }

    pub fn reset_platform_order(&mut self) {
        self.platform_order = DEFAULT_PLATFORM_ORDER.to_vec();
        self.platform_enabled = ALL_PLATFORMS
            .into_iter()
            .map(|platform| (platform_name(&platform).to_owned(), Value::Bool(true)))
            .collect();
    }

    pub fn set_script_enabled(&mut self, script_id: &str, enabled: bool) {
        if script_id.is_empty() {
            return;
        }
        self.script_enabled
            .insert(script_id.to_owned(), Value::Bool(enabled));
    }

    pub fn move_script(&mut self, script_id: &str, direction: i8) {
        move_item(&mut self.script_order, |item| item == script_id, direction);
    }

    pub fn sync_scripts(&mut self, script_ids: &[String]) {
        let valid_ids = script_ids
            .iter()
            .filter(|id| !id.is_empty())
            .collect::<Vec<_>>();
        let mut next_order = Vec::new();
        for id in &self.script_order {
            if valid_ids.contains(&id) && !next_order.contains(id) {
                next_order.push(id.clone());
            }
        }
        for id in valid_ids {
            if !next_order.contains(id) {
                next_order.push(id.clone());
            }
        }

        self.script_enabled = next_order
            .iter()
            .map(|id| {
                let enabled = self
                    .script_enabled
                    .get(id)
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                (id.clone(), Value::Bool(enabled))
            })
            .collect();
        self.script_order = next_order;
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn stage_enabled(&self, id: SourceSwitchStageId) -> bool {
        self.enabled
            && self
                .stages
                .iter()
                .find(|stage| stage.id == id)
                .is_none_or(|stage| stage.enabled)
    }

    pub fn enabled_stages_in_order(&self) -> Vec<SourceSwitchStageId> {
        if !self.enabled {
            return Vec::new();
        }
        self.stages
            .iter()
            .filter(|stage| stage.enabled)
            .map(|stage| stage.id)
            .collect()
    }

    pub fn enabled_platform_order(&self) -> Vec<Platform> {
        self.platform_order
            .iter()
            .filter(|platform| {
                self.platform_enabled
                    .get(platform_name(platform))
                    .is_none_or(|enabled| enabled != &Value::Bool(false))
            })
            .cloned()
            .collect()
    }

    pub fn enabled_script_order(&self) -> (Vec<String>, bool) {
        (
            self.script_order
                .iter()
                .filter(|id| {
                    self.script_enabled
                        .get(*id)
                        .is_none_or(|enabled| enabled != &Value::Bool(false))
                })
                .cloned()
                .collect(),
            true,
        )
    }
}

fn sanitize_stages(candidate: Option<&Value>) -> Vec<SourceSwitchStage> {
    let mut stages = Vec::new();
    let mut seen = Vec::new();
    if let Some(items) = candidate.and_then(Value::as_array) {
        for item in items {
            let Some(id) = item.get("id").and_then(SourceSwitchStageId::from_value) else {
                continue;
            };
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            stages.push(SourceSwitchStage {
                id,
                enabled: item.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            });
        }
    }
    for id in DEFAULT_STAGES {
        if !seen.contains(&id) {
            stages.push(SourceSwitchStage { id, enabled: true });
        }
    }
    stages
}

fn sanitize_platform_order(candidate: Option<&Value>) -> Vec<Platform> {
    let Some(items) = candidate.and_then(Value::as_array) else {
        return DEFAULT_PLATFORM_ORDER.to_vec();
    };
    let mut platforms = Vec::new();
    for item in items {
        let Some(platform) = item.as_str().and_then(parse_platform) else {
            continue;
        };
        if !platforms.contains(&platform) {
            platforms.push(platform);
        }
    }
    for platform in DEFAULT_PLATFORM_ORDER {
        if !platforms.contains(&platform) {
            platforms.push(platform);
        }
    }
    platforms
}

fn sanitize_platform_enabled(candidate: Option<&Value>) -> BTreeMap<String, Value> {
    let mut enabled = ALL_PLATFORMS
        .into_iter()
        .map(|platform| (platform_name(&platform).to_owned(), Value::Bool(true)))
        .collect::<BTreeMap<_, _>>();
    if let Some(items) = candidate.and_then(Value::as_object) {
        for (name, value) in items {
            enabled.insert(name.clone(), value.clone());
        }
    }
    enabled
}

fn parse_platform(value: &str) -> Option<Platform> {
    match value {
        "netease" => Some(Platform::Netease),
        "qq" => Some(Platform::Qq),
        "kuwo" => Some(Platform::Kuwo),
        "kugou" => Some(Platform::Kugou),
        "migu" => Some(Platform::Migu),
        _ => None,
    }
}

fn platform_name(platform: &Platform) -> &'static str {
    match platform {
        Platform::Netease => "netease",
        Platform::Qq => "qq",
        Platform::Kuwo => "kuwo",
        Platform::Kugou => "kugou",
        Platform::Migu => "migu",
    }
}

fn move_item<T>(items: &mut [T], matches: impl Fn(&T) -> bool, direction: i8) {
    let Some(index) = items.iter().position(matches) else {
        return;
    };
    let next = index as isize + isize::from(direction);
    if !(0..items.len() as isize).contains(&next) {
        return;
    }
    items.swap(index, next as usize);
}
