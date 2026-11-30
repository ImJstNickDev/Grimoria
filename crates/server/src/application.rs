use grimoria_protocol::{ReleaseInfo, StatusResponse};

#[derive(Clone)]
pub struct StatusService {
    release: ReleaseInfo,
}

impl StatusService {
    pub fn new(release: ReleaseInfo) -> Self {
        Self { release }
    }

    pub fn status(&self, correlation_id: String) -> StatusResponse {
        StatusResponse::new(correlation_id, self.release.clone())
    }
}
