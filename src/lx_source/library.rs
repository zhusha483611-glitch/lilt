use crate::error::AppError;
use crate::model::backup::{BackupLxScriptInfo, BackupLxSource, LxBackupState};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

pub type LxSourceResult<T> = Result<T, AppError>;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LxSourceScriptInfo {
    pub name: String,
    pub description: String,
    pub author: String,
    pub homepage: String,
    pub version: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LxManagedSource {
    pub id: String,
    #[serde(rename = "type")]
    pub source_type: LxManagedSourceType,
    pub path: String,
    pub url: Option<String>,
    pub imported_at: i64,
    pub allow_show_update_alert: bool,
    pub exists: bool,
    pub is_active: bool,
    pub script_info: LxSourceScriptInfo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_script: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LxManagedSourceType {
    Local,
    Url,
}

impl LxManagedSource {
    pub fn new_local(
        id: impl Into<String>,
        path: impl Into<String>,
        script_info: LxSourceScriptInfo,
        imported_at: i64,
    ) -> Self {
        Self {
            id: id.into(),
            source_type: LxManagedSourceType::Local,
            path: path.into(),
            url: None,
            imported_at,
            allow_show_update_alert: true,
            exists: true,
            is_active: false,
            script_info,
            raw_script: None,
        }
    }

    pub fn new_url(
        id: impl Into<String>,
        url: impl Into<String>,
        path: impl Into<String>,
        script_info: LxSourceScriptInfo,
        imported_at: i64,
        raw_script: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            source_type: LxManagedSourceType::Url,
            path: path.into(),
            url: Some(url.into()),
            imported_at,
            allow_show_update_alert: true,
            exists: true,
            is_active: false,
            script_info,
            raw_script: Some(raw_script.into()),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LxSourceUpdateAlert {
    pub source_id: Option<String>,
    pub name: String,
    pub description: String,
    pub version: String,
    pub script_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_url: Option<String>,
    pub log: String,
}

impl LxSourceUpdateAlert {
    pub fn for_source(
        source_id: impl Into<String>,
        name: impl Into<String>,
        log: impl Into<String>,
    ) -> Self {
        Self {
            source_id: Some(source_id.into()),
            name: name.into(),
            description: String::new(),
            version: String::new(),
            script_url: None,
            update_url: None,
            log: log.into(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct PersistedLxSourceLibrary {
    #[serde(default)]
    active_source_id: Option<String>,
    #[serde(default)]
    sources: Vec<PersistedLxManagedSource>,
    #[serde(default)]
    script_path: Option<String>,
    #[serde(default)]
    script_url: Option<String>,
    #[serde(default = "default_allow_show_update_alert")]
    allow_show_update_alert: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct PersistedLxManagedSource {
    id: String,
    #[serde(rename = "type")]
    source_type: LxManagedSourceType,
    path: String,
    url: Option<String>,
    imported_at: i64,
    allow_show_update_alert: bool,
    script_info: LxSourceScriptInfo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    raw_script: Option<String>,
}

impl From<&LxManagedSource> for PersistedLxManagedSource {
    fn from(source: &LxManagedSource) -> Self {
        Self {
            id: source.id.clone(),
            source_type: source.source_type,
            path: source.path.clone(),
            url: source.url.clone(),
            imported_at: source.imported_at,
            allow_show_update_alert: source.allow_show_update_alert,
            script_info: source.script_info.clone(),
            raw_script: source.raw_script.clone(),
        }
    }
}

impl From<PersistedLxManagedSource> for LxManagedSource {
    fn from(source: PersistedLxManagedSource) -> Self {
        Self {
            id: source.id,
            source_type: source.source_type,
            path: source.path,
            url: source.url,
            imported_at: source.imported_at,
            allow_show_update_alert: source.allow_show_update_alert,
            exists: false,
            is_active: false,
            script_info: source.script_info,
            raw_script: source.raw_script,
        }
    }
}

fn default_allow_show_update_alert() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq)]
pub struct LxSourceLibrary {
    sources: Vec<LxManagedSource>,
    active_source_id: Option<String>,
    configured_script_path: Option<String>,
    configured_script_url: Option<String>,
    allow_show_update_alert: bool,
    pending_update_alerts: Vec<LxSourceUpdateAlert>,
    seen_update_alert_keys: HashSet<String>,
}

impl Default for LxSourceLibrary {
    fn default() -> Self {
        Self::new()
    }
}

impl LxSourceLibrary {
    pub fn new() -> Self {
        Self {
            sources: Vec::new(),
            active_source_id: None,
            configured_script_path: None,
            configured_script_url: None,
            allow_show_update_alert: true,
            pending_update_alerts: Vec::new(),
            seen_update_alert_keys: HashSet::new(),
        }
    }

    pub fn sources(&self) -> &[LxManagedSource] {
        &self.sources
    }

    pub fn active_source_id(&self) -> Option<&str> {
        self.active_source_id.as_deref()
    }

    pub fn configured_script_path(&self) -> Option<&str> {
        self.configured_script_path.as_deref()
    }

    pub fn configured_script_url(&self) -> Option<&str> {
        self.configured_script_url.as_deref()
    }

    pub fn global_allow_update_alert(&self) -> bool {
        self.allow_show_update_alert
    }

    pub fn allow_show_update_alert(&self) -> bool {
        self.active_source_id
            .as_deref()
            .and_then(|id| self.sources.iter().find(|source| source.id == id))
            .map_or(self.allow_show_update_alert, |source| {
                source.allow_show_update_alert
            })
    }

    pub fn add_source(&mut self, mut source: LxManagedSource) -> LxSourceResult<()> {
        validate_source(&source)?;
        let existing_index = self.sources.iter().position(|item| {
            item.id == source.id
                || item.path == source.path
                || (item.url.is_some() && item.url == source.url)
        });
        if let Some(index) = existing_index {
            let existing = &self.sources[index];
            source.id = existing.id.clone();
            source.imported_at = existing.imported_at;
            source.allow_show_update_alert = existing.allow_show_update_alert;
            source.is_active = true;
            self.active_source_id = Some(source.id.clone());
            self.configured_script_path = Some(source.path.clone());
            self.configured_script_url = source.url.clone();
            self.sources[index] = source;
            let active_id = self.active_source_id.as_deref().unwrap_or_default();
            for item in self.sources.iter_mut().filter(|item| item.id != active_id) {
                item.is_active = false;
            }
            return Ok(());
        }
        source.is_active = true;
        self.active_source_id = Some(source.id.clone());
        self.configured_script_path = Some(source.path.clone());
        self.configured_script_url = source.url.clone();
        for item in &mut self.sources {
            item.is_active = false;
        }
        self.sources.push(source);
        Ok(())
    }

    pub fn import_source(&mut self, source: LxManagedSource) -> LxSourceResult<()> {
        self.add_source(source)
    }

    pub fn remove_source(&mut self, source_id: &str) -> bool {
        let original_len = self.sources.len();
        self.sources.retain(|source| source.id != source_id);
        if self.sources.len() == original_len {
            return false;
        }
        if self.active_source_id.as_deref() == Some(source_id) {
            self.active_source_id = None;
            self.configured_script_path = None;
            self.configured_script_url = None;
            for source in &mut self.sources {
                source.is_active = false;
            }
        }
        self.pending_update_alerts
            .retain(|alert| alert.source_id.as_deref() != Some(source_id));
        true
    }

    pub fn switch_source(&mut self, source_id: Option<&str>) -> LxSourceResult<()> {
        if let Some(source_id) = source_id {
            let Some(source) = self.sources.iter().find(|source| source.id == source_id) else {
                return Err(AppError::InvalidInput("未找到目标音源".to_owned()));
            };
            self.active_source_id = Some(source_id.to_owned());
            self.configured_script_path = Some(source.path.clone());
            self.configured_script_url = source.url.clone();
        } else {
            self.active_source_id = None;
            self.configured_script_path = None;
            self.configured_script_url = None;
        }
        for source in &mut self.sources {
            source.is_active = self.active_source_id.as_deref() == Some(source.id.as_str());
        }
        Ok(())
    }

    pub fn set_allow_show_update_alert(&mut self, enabled: bool) {
        if let Some(source_id) = self.active_source_id.clone() {
            let _ = self.set_source_allow_update_alert(&source_id, enabled);
            self.allow_show_update_alert = enabled;
            return;
        }
        self.set_global_allow_update_alert(enabled);
    }

    pub fn set_global_allow_update_alert(&mut self, enabled: bool) {
        self.allow_show_update_alert = enabled;
        if !enabled {
            self.pending_update_alerts.clear();
        }
    }

    pub fn set_source_allow_show_update_alert(
        &mut self,
        source_id: &str,
        enabled: bool,
    ) -> LxSourceResult<()> {
        self.set_source_allow_update_alert(source_id, enabled)
    }

    pub fn set_source_allow_update_alert(
        &mut self,
        source_id: &str,
        enabled: bool,
    ) -> LxSourceResult<()> {
        let Some(source) = self
            .sources
            .iter_mut()
            .find(|source| source.id == source_id)
        else {
            return Err(AppError::InvalidInput("未找到目标音源".to_owned()));
        };
        source.allow_show_update_alert = enabled;
        if self.active_source_id.as_deref() == Some(source_id) {
            self.allow_show_update_alert = enabled;
        }
        if !enabled && self.active_source_id.as_deref() == Some(source_id) {
            self.pending_update_alerts
                .retain(|alert| alert.source_id.as_deref() != Some(source_id));
        }
        Ok(())
    }

    pub fn receive_update_alert(&mut self, mut alert: LxSourceUpdateAlert) -> bool {
        alert.log = alert.log.trim().to_owned();
        if alert.log.is_empty() || !self.alerts_enabled_for(alert.source_id.as_deref()) {
            return false;
        }
        let source_path = alert
            .source_id
            .as_deref()
            .and_then(|id| self.sources.iter().find(|source| source.id == id))
            .map_or("", |source| source.path.as_str());
        let key = [
            alert.source_id.as_deref().unwrap_or_default(),
            source_path,
            &alert.version,
            alert.update_url.as_deref().unwrap_or_default(),
            &alert.log,
        ]
        .join("::");
        if !self.seen_update_alert_keys.insert(key) {
            return false;
        }
        self.pending_update_alerts.push(alert);
        true
    }

    pub fn pending_update_alerts(&self) -> &[LxSourceUpdateAlert] {
        &self.pending_update_alerts
    }

    pub fn consume_alerts(&mut self) -> Vec<LxSourceUpdateAlert> {
        self.consume_update_alerts()
    }

    pub fn consume_update_alerts(&mut self) -> Vec<LxSourceUpdateAlert> {
        std::mem::take(&mut self.pending_update_alerts)
    }

    pub fn export_backup_state(&self) -> LxBackupState {
        LxBackupState {
            sources: self.sources.iter().filter_map(to_backup_source).collect(),
            active_source_id: self.active_source_id.clone(),
        }
    }

    pub fn restore_backup_state(&mut self, backup: LxBackupState) -> LxSourceResult<()> {
        let mut restored = Vec::with_capacity(backup.sources.len());
        for source in backup.sources {
            restored.push(from_backup_source(source)?);
        }
        let active = backup
            .active_source_id
            .filter(|id| {
                restored
                    .iter()
                    .any(|source: &LxManagedSource| &source.id == id)
            })
            .or_else(|| {
                restored
                    .iter()
                    .find(|source| source.is_active)
                    .map(|source| source.id.clone())
            });
        for source in &mut restored {
            source.is_active = active.as_deref() == Some(source.id.as_str());
        }
        self.sources = restored;
        self.active_source_id = active;
        self.configured_script_path = self
            .active_source_id
            .as_deref()
            .and_then(|id| self.sources.iter().find(|source| source.id == id))
            .map(|source| source.path.clone());
        self.configured_script_url = self
            .active_source_id
            .as_deref()
            .and_then(|id| self.sources.iter().find(|source| source.id == id))
            .and_then(|source| source.url.clone());
        self.pending_update_alerts.clear();
        self.seen_update_alert_keys.clear();
        Ok(())
    }

    pub fn to_persisted(&self) -> Value {
        serde_json::to_value(PersistedLxSourceLibrary {
            active_source_id: self.active_source_id.clone(),
            sources: self
                .sources
                .iter()
                .map(PersistedLxManagedSource::from)
                .collect(),
            script_path: self.configured_script_path.clone(),
            script_url: self.configured_script_url.clone(),
            allow_show_update_alert: self.allow_show_update_alert,
        })
        .expect("LX source state is serializable")
    }

    pub fn from_persisted(value: &Value) -> Self {
        let persisted_value = value.get("state").unwrap_or(value);
        let Ok(persisted) =
            serde_json::from_value::<PersistedLxSourceLibrary>(persisted_value.clone())
        else {
            return Self::new();
        };
        let mut sources = persisted
            .sources
            .into_iter()
            .map(LxManagedSource::from)
            .collect::<Vec<_>>();
        sources.retain(|source| validate_source(source).is_ok());
        let active = persisted
            .active_source_id
            .filter(|id| sources.iter().any(|source| &source.id == id));
        for source in &mut sources {
            source.is_active = active.as_deref() == Some(source.id.as_str());
        }
        let configured_script_path = active
            .as_deref()
            .and_then(|id| sources.iter().find(|source| source.id == id))
            .map(|source| source.path.clone())
            .or(persisted.script_path);
        let configured_script_url = active
            .as_deref()
            .and_then(|id| sources.iter().find(|source| source.id == id))
            .and_then(|source| source.url.clone())
            .or(persisted.script_url);
        Self {
            sources,
            active_source_id: active,
            configured_script_path,
            configured_script_url,
            allow_show_update_alert: persisted.allow_show_update_alert,
            pending_update_alerts: Vec::new(),
            seen_update_alert_keys: HashSet::new(),
        }
    }

    fn alerts_enabled_for(&self, source_id: Option<&str>) -> bool {
        if !self.allow_show_update_alert {
            return false;
        }
        source_id
            .and_then(|id| self.sources.iter().find(|source| source.id == id))
            .map_or(self.allow_show_update_alert, |source| {
                source.allow_show_update_alert
            })
    }
}

fn validate_source(source: &LxManagedSource) -> LxSourceResult<()> {
    if source.id.trim().is_empty()
        || source.path.trim().is_empty()
        || source.script_info.name.trim().is_empty()
    {
        return Err(AppError::InvalidInput("LX 音源缺少必需字段".to_owned()));
    }
    Ok(())
}

fn to_backup_source(source: &LxManagedSource) -> Option<BackupLxSource> {
    let raw_script = source.raw_script.as_deref()?;
    if raw_script.trim().is_empty() {
        return None;
    }
    let added_at = DateTime::<Utc>::from_timestamp_millis(source.imported_at)
        .unwrap_or_else(Utc::now)
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    Some(BackupLxSource {
        id: source.id.clone(),
        info: BackupLxScriptInfo {
            name: source.script_info.name.clone(),
            description: Some(Some(source.script_info.description.clone())),
            version: Some(Some(source.script_info.version.clone())),
            author: Some(Some(source.script_info.author.clone())),
            homepage: Some(Some(source.script_info.homepage.clone())),
            raw_script: raw_script.to_owned(),
        },
        added_at,
        is_active: source.is_active,
        allow_show_update_alert: source.allow_show_update_alert,
    })
}

fn from_backup_source(source: BackupLxSource) -> LxSourceResult<LxManagedSource> {
    let id = source.id.trim();
    let raw_script = source.info.raw_script.trim().to_owned();
    if id.is_empty() || source.info.name.trim().is_empty() || raw_script.is_empty() {
        return Err(AppError::InvalidInput("LX 备份音源缺少必需字段".to_owned()));
    }
    let imported_at = DateTime::parse_from_rfc3339(&source.added_at).map_or_else(
        |_| Utc::now().timestamp_millis(),
        |time| time.timestamp_millis(),
    );
    Ok(LxManagedSource {
        id: id.to_owned(),
        source_type: LxManagedSourceType::Url,
        path: format!("lx://{id}"),
        url: None,
        imported_at,
        allow_show_update_alert: source.allow_show_update_alert,
        exists: true,
        is_active: source.is_active,
        script_info: LxSourceScriptInfo {
            name: source.info.name,
            description: source.info.description.flatten().unwrap_or_default(),
            version: source.info.version.flatten().unwrap_or_default(),
            author: source.info.author.flatten().unwrap_or_default(),
            homepage: source.info.homepage.flatten().unwrap_or_default(),
        },
        raw_script: Some(raw_script),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(name: &str) -> LxSourceScriptInfo {
        LxSourceScriptInfo {
            name: name.to_owned(),
            description: String::new(),
            author: String::new(),
            homepage: String::new(),
            version: "1.0.0".to_owned(),
        }
    }

    fn source(id: &str) -> LxManagedSource {
        LxManagedSource::new_local(id, format!("/tmp/{id}.js"), info(id), 1_700_000_000_000)
    }

    #[test]
    fn adding_source_activates_it_and_switching_keeps_single_active_source() {
        let mut library = LxSourceLibrary::new();
        assert!(library.add_source(source("one")).is_ok());
        assert_eq!(library.active_source_id(), Some("one"));
        assert!(library.add_source(source("two")).is_ok());
        assert_eq!(library.active_source_id(), Some("two"));
        assert!(library.switch_source(Some("one")).is_ok());
        assert_eq!(library.active_source_id(), Some("one"));
        assert_eq!(
            library
                .sources()
                .iter()
                .filter(|item| item.is_active)
                .count(),
            1
        );
        assert!(library.switch_source(Some("missing")).is_err());
    }

    #[test]
    fn importing_an_existing_url_keeps_its_id_and_alert_preference() {
        let mut library = LxSourceLibrary::new();
        let mut original = LxManagedSource::new_url(
            "one",
            "https://example.test/source.js",
            "/tmp/source.js",
            info("source"),
            7,
            "script",
        );
        original.allow_show_update_alert = false;
        library.add_source(original).unwrap();

        let imported = LxManagedSource::new_url(
            "new-id",
            "https://example.test/source.js",
            "/tmp/source-new.js",
            info("updated source"),
            9,
            "new script",
        );
        library.import_source(imported).unwrap();

        assert_eq!(library.sources().len(), 1);
        assert_eq!(library.sources()[0].id, "one");
        assert_eq!(library.sources()[0].imported_at, 7);
        assert!(!library.sources()[0].allow_show_update_alert);
        assert_eq!(
            library.sources()[0].raw_script.as_deref(),
            Some("new script")
        );
    }

    #[test]
    fn url_source_raw_script_survives_persistence_and_restart() {
        let mut library = LxSourceLibrary::new();
        let script = "/* @name Fixture */\nlx.send(lx.EVENT_NAMES.inited, {});";
        library
            .add_source(LxManagedSource::new_url(
                "remote",
                "https://example.test/source.js",
                "/app/lx-source-imports/fixture.js",
                info("Fixture"),
                1_700_000_000_000,
                script,
            ))
            .unwrap();

        let persisted = library.to_persisted();
        assert_eq!(persisted["sources"][0]["rawScript"], script);

        let restored = LxSourceLibrary::from_persisted(&persisted);
        assert_eq!(restored.active_source_id(), Some("remote"));
        assert_eq!(restored.sources()[0].raw_script.as_deref(), Some(script));
        assert_eq!(
            restored.configured_script_path(),
            Some("/app/lx-source-imports/fixture.js")
        );
        assert_eq!(
            restored.configured_script_url(),
            Some("https://example.test/source.js")
        );
    }

    #[test]
    fn switching_source_updates_persisted_script_path_and_url() {
        let mut library = LxSourceLibrary::new();
        library
            .add_source(LxManagedSource::new_url(
                "one",
                "https://example.test/one.js",
                "/imports/one.js",
                info("one"),
                1,
                "one",
            ))
            .unwrap();
        library
            .add_source(LxManagedSource::new_url(
                "two",
                "https://example.test/two.js",
                "/imports/two.js",
                info("two"),
                2,
                "two",
            ))
            .unwrap();

        library.switch_source(Some("one")).unwrap();
        assert_eq!(library.configured_script_path(), Some("/imports/one.js"));
        assert_eq!(
            library.configured_script_url(),
            Some("https://example.test/one.js")
        );
        assert_eq!(library.to_persisted()["scriptPath"], "/imports/one.js");
        assert_eq!(
            library.to_persisted()["scriptUrl"],
            "https://example.test/one.js"
        );

        library.switch_source(None).unwrap();
        assert_eq!(library.configured_script_path(), None);
        assert_eq!(library.configured_script_url(), None);
    }

    #[test]
    fn remove_active_source_selects_no_source_and_unknown_remove_is_a_noop() {
        let mut library = LxSourceLibrary::new();
        library.add_source(source("one")).unwrap();
        assert!(library.remove_source("one"));
        assert!(library.sources().is_empty());
        assert_eq!(library.active_source_id(), None);
        assert!(!library.remove_source("missing"));
    }

    #[test]
    fn backup_restore_preserves_script_and_alert_preferences() {
        let mut library = LxSourceLibrary::new();
        let mut item = source("one");
        item.raw_script = Some("/* @name one */".to_owned());
        item.allow_show_update_alert = false;
        library.add_source(item).unwrap();
        let backup = library.export_backup_state();
        assert_eq!(backup.active_source_id.as_deref(), Some("one"));
        assert_eq!(backup.sources[0].info.raw_script, "/* @name one */");
        assert!(!backup.sources[0].allow_show_update_alert);

        let mut restored = LxSourceLibrary::new();
        restored.restore_backup_state(backup).unwrap();
        assert_eq!(restored.active_source_id(), Some("one"));
        assert_eq!(
            restored.sources()[0].raw_script.as_deref(),
            Some("/* @name one */")
        );
        assert!(!restored.sources()[0].allow_show_update_alert);
    }

    #[test]
    fn update_alerts_require_preferences_and_are_deduplicated_until_consumed() {
        let mut library = LxSourceLibrary::new();
        let mut item = source("one");
        item.allow_show_update_alert = true;
        library.add_source(item).unwrap();
        let alert = LxSourceUpdateAlert {
            source_id: Some("one".to_owned()),
            name: "one".to_owned(),
            description: String::new(),
            version: "2.0.0".to_owned(),
            script_url: Some("https://example.test/one.js".to_owned()),
            update_url: Some("https://example.test/release".to_owned()),
            log: "new".to_owned(),
        };
        assert!(library.receive_update_alert(alert.clone()));
        assert!(!library.receive_update_alert(alert.clone()));
        assert_eq!(library.pending_update_alerts().len(), 1);
        assert_eq!(library.consume_update_alerts(), vec![alert.clone()]);
        assert!(library.consume_update_alerts().is_empty());
        assert!(!library.receive_update_alert(alert));
    }

    #[test]
    fn disabling_source_preference_clears_queued_alerts_for_that_source() {
        let mut library = LxSourceLibrary::new();
        library.add_source(source("one")).unwrap();
        let alert = LxSourceUpdateAlert::for_source("one", "one", "log");
        assert!(library.receive_update_alert(alert));
        library.set_source_allow_update_alert("one", false).unwrap();
        assert!(library.pending_update_alerts().is_empty());
        assert!(
            !library.receive_update_alert(LxSourceUpdateAlert::for_source("one", "one", "log 2"))
        );
    }

    #[test]
    fn persisted_state_keeps_active_source_and_global_preference() {
        let mut library = LxSourceLibrary::new();
        library.add_source(source("one")).unwrap();
        library.set_global_allow_update_alert(false);
        let persisted = library.to_persisted();
        assert!(persisted["sources"][0].get("isActive").is_none());
        assert!(persisted["sources"][0].get("exists").is_none());
        assert!(persisted["sources"][0].get("rawScript").is_none());
        let restored = LxSourceLibrary::from_persisted(&persisted);
        assert_eq!(restored.active_source_id(), Some("one"));
        assert!(!restored.global_allow_update_alert());
        assert_eq!(restored.sources()[0].id, library.sources()[0].id);
        assert!(restored.sources()[0].is_active);
        assert!(!restored.sources()[0].exists);
    }

    #[test]
    fn persisted_legacy_sources_without_raw_script_still_restore() {
        let value = serde_json::json!({
            "activeSourceId": "legacy",
            "sources": [{
                "id": "legacy",
                "type": "url",
                "path": "/imports/legacy.js",
                "url": "https://example.test/legacy.js",
                "importedAt": 1,
                "allowShowUpdateAlert": true,
                "scriptInfo": {
                    "name": "legacy",
                    "description": "",
                    "author": "",
                    "homepage": "",
                    "version": "1"
                }
            }]
        });

        let restored = LxSourceLibrary::from_persisted(&value);
        assert_eq!(restored.active_source_id(), Some("legacy"));
        assert_eq!(restored.sources()[0].raw_script, None);
    }

    #[test]
    fn source_preference_controls_alerts_for_active_source() {
        let mut library = LxSourceLibrary::new();
        library.add_source(source("one")).unwrap();
        library.set_allow_show_update_alert(false);
        assert!(!library.sources()[0].allow_show_update_alert);
        assert!(
            !library.receive_update_alert(LxSourceUpdateAlert::for_source("one", "one", "update"))
        );
        library.set_allow_show_update_alert(true);
        assert!(
            library.receive_update_alert(LxSourceUpdateAlert::for_source("one", "one", "update"))
        );
    }

    #[test]
    fn malformed_backup_source_is_rejected_without_partial_restore() {
        let mut library = LxSourceLibrary::new();
        library.add_source(source("existing")).unwrap();
        let backup = LxBackupState {
            sources: vec![BackupLxSource {
                id: "".to_owned(),
                info: BackupLxScriptInfo {
                    name: "bad".to_owned(),
                    description: None,
                    version: None,
                    author: None,
                    homepage: None,
                    raw_script: String::new(),
                },
                added_at: "2026-12-24T00:00:00Z".to_owned(),
                is_active: true,
                allow_show_update_alert: true,
            }],
            active_source_id: None,
        };
        assert!(library.restore_backup_state(backup).is_err());
        assert_eq!(library.sources()[0].id, "existing");
    }
}
