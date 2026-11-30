use grimoria_protocol::{ApiError, ErrorResponse, ReleaseInfo, StatusResponse};
use serde_json::{Value, from_str, to_value};

fn fixture() -> Value {
    from_str(include_str!("../../../contracts/status-v1.json")).unwrap()
}

#[test]
fn status_response_matches_shared_fixture() {
    let response = StatusResponse::new(
        "e566fd10-0116-410e-bf8c-f27aabfcb57f".into(),
        ReleaseInfo {
            version: "0.1.0".into(),
            revision: "0123456789abcdef0123456789abcdef01234567".into(),
        },
    );

    assert_eq!(to_value(response).unwrap(), fixture()["status"]);
}

#[test]
fn error_response_matches_shared_fixture() {
    let response = ErrorResponse::new(
        "ab36da77-05c3-4f4e-9f32-42b00a5f3b79".into(),
        ApiError {
            code: "method_not_allowed".into(),
            message: "Method not allowed".into(),
        },
    );

    assert_eq!(to_value(response).unwrap(), fixture()["error"]);
}
