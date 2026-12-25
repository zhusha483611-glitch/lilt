use chrono::{SecondsFormat, Utc};
use reqwest::Client;

use crate::backup::parse::parse_webdav_backup_data;
use crate::error::{AppError, AppResult};
use crate::local_storage::JsonDocumentStore;
use crate::model::backup::{WebDavBackupConfig, WebDavBackupData};
use crate::webdav::{self, DEFAULT_WEBDAV_REMOTE_DIRECTORY, WebDavRemoteFile};

const WEBDAV_CONFIG_DOCUMENT: &str = "webdav-config";

pub struct WebDavBackupService<'a> {
    store: &'a JsonDocumentStore,
    client: &'a Client,
}

impl<'a> WebDavBackupService<'a> {
    pub fn new(store: &'a JsonDocumentStore, client: &'a Client) -> Self {
        Self { store, client }
    }

    pub fn stored_config(&self) -> AppResult<WebDavBackupConfig> {
        let Some(value) = self
            .store
            .read(WEBDAV_CONFIG_DOCUMENT)
            .map_err(|error| AppError::Storage(error.to_string()))?
        else {
            return Ok(default_config());
        };
        serde_json::from_value(value).map_err(|error| AppError::Storage(error.to_string()))
    }

    pub fn save_config(&self, config: &WebDavBackupConfig) -> AppResult<()> {
        let value =
            serde_json::to_value(config).map_err(|error| AppError::Storage(error.to_string()))?;
        self.store
            .write_immediate(WEBDAV_CONFIG_DOCUMENT, value)
            .map_err(|error| AppError::Storage(error.to_string()))
    }

    pub async fn test_connection(
        &self,
        config: &WebDavBackupConfig,
    ) -> AppResult<WebDavBackupConfig> {
        webdav::test_webdav_connection(self.client, config).await
    }

    pub async fn ensure_directory(
        &self,
        config: &WebDavBackupConfig,
    ) -> AppResult<WebDavBackupConfig> {
        webdav::ensure_webdav_directory(self.client, config).await
    }

    pub async fn list_backups(
        &self,
        config: &WebDavBackupConfig,
    ) -> AppResult<Vec<WebDavRemoteFile>> {
        webdav::list_webdav_backups(self.client, config).await
    }

    pub async fn upload_backup(
        &self,
        config: &WebDavBackupConfig,
        file_name: &str,
        content: &str,
    ) -> AppResult<()> {
        webdav::upload_webdav_backup(self.client, config, file_name, content).await
    }

    pub async fn upload_backup_data(
        &self,
        config: &WebDavBackupConfig,
        file_name: &str,
        backup: &WebDavBackupData,
    ) -> AppResult<()> {
        let content = serde_json::to_string_pretty(&backup)
            .map_err(|error| AppError::Parse(error.to_string()))?;
        self.upload_backup(config, file_name, &content).await?;
        Ok(())
    }

    pub async fn download_backup(
        &self,
        config: &WebDavBackupConfig,
        file: &WebDavRemoteFile,
    ) -> AppResult<String> {
        webdav::download_webdav_backup(self.client, config, file).await
    }

    pub async fn download_backup_data(
        &self,
        config: &WebDavBackupConfig,
        file: &WebDavRemoteFile,
    ) -> AppResult<WebDavBackupData> {
        let content = self.download_backup(config, file).await?;
        let value =
            serde_json::from_str(&content).map_err(|error| AppError::Parse(error.to_string()))?;
        let now = Utc::now();
        parse_webdav_backup_data(
            &value,
            now.timestamp_millis() as f64,
            &now.to_rfc3339_opts(SecondsFormat::Millis, true),
        )
        .map_err(AppError::Parse)
    }

    pub async fn delete_backup(
        &self,
        config: &WebDavBackupConfig,
        file: &WebDavRemoteFile,
    ) -> AppResult<()> {
        webdav::delete_webdav_backup(self.client, config, file).await
    }
}

fn default_config() -> WebDavBackupConfig {
    WebDavBackupConfig {
        server_url: String::new(),
        username: String::new(),
        password: String::new(),
        remote_directory: DEFAULT_WEBDAV_REMOTE_DIRECTORY.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn store() -> (JsonDocumentStore, std::path::PathBuf) {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock is after the Unix epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("sollin-webdav-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        (JsonDocumentStore::new(&root), root)
    }

    #[test]
    fn stored_config_defaults_to_the_webdav_backup_directory() {
        let (store, root) = store();
        let client = Client::new();
        let service = WebDavBackupService::new(&store, &client);

        assert_eq!(
            service.stored_config().unwrap(),
            WebDavBackupConfig {
                server_url: String::new(),
                username: String::new(),
                password: String::new(),
                remote_directory: DEFAULT_WEBDAV_REMOTE_DIRECTORY.to_owned(),
            }
        );

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn saved_config_is_returned_without_changing_its_values() {
        let (store, root) = store();
        let client = Client::new();
        let service = WebDavBackupService::new(&store, &client);
        let config = WebDavBackupConfig {
            server_url: "https://dav.example.test/base/".to_owned(),
            username: " user ".to_owned(),
            password: " pass ".to_owned(),
            remote_directory: "backups/team".to_owned(),
        };

        service.save_config(&config).unwrap();

        assert_eq!(service.stored_config().unwrap(), config);

        std::fs::remove_dir_all(root).unwrap();
    }
}
