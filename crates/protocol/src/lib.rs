use serde::Serialize;

pub const PROTOCOL_VERSION: u32 = 1;
pub const STATUS_PATH: &str = "/api/v1/status";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusResponse {
    protocol_version: u32,
    pub correlation_id: String,
    pub release: ReleaseInfo,
}

impl StatusResponse {
    pub fn new(correlation_id: String, release: ReleaseInfo) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            correlation_id,
            release,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ReleaseInfo {
    pub version: String,
    pub revision: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorResponse {
    protocol_version: u32,
    pub correlation_id: String,
    pub error: ApiError,
}

impl ErrorResponse {
    pub fn new(correlation_id: String, error: ApiError) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            correlation_id,
            error,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ApiError {
    pub code: String,
    pub message: String,
}
