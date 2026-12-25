use serde::{Deserialize, Serialize};

use crate::model::data_sync::DataSyncSnapshot;

/// The Electron desktop runtime uses 23332; the renderer/web compatibility
/// service historically uses 9527. They are separate entry points, so neither
/// value is treated as a universal default here.
pub const ELECTRON_DEFAULT_DATA_SYNC_PORT: u16 = 23_332;
pub const RENDERER_DEFAULT_DATA_SYNC_PORT: u16 = 9_527;
pub const DATA_SYNC_SOCKET_PATH: &str = "/socket";

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum DataSyncWireMessage {
    Snapshot { snapshot: Box<DataSyncSnapshot> },
    Ping,
    Pong { at: f64 },
}

#[derive(Debug)]
pub struct DataSyncMessageError(serde_json::Error);

impl std::fmt::Display for DataSyncMessageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "invalid data sync message: {}", self.0)
    }
}

impl std::error::Error for DataSyncMessageError {}

pub fn parse_wire_message(input: &str) -> Result<DataSyncWireMessage, DataSyncMessageError> {
    serde_json::from_str(input).map_err(DataSyncMessageError)
}

pub fn encode_wire_message(message: &DataSyncWireMessage) -> Result<String, serde_json::Error> {
    serde_json::to_string(message)
}
