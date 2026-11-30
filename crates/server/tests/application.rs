use grimoria_protocol::ReleaseInfo;
use grimoria_server::application::StatusService;

#[test]
fn status_carries_the_build_metadata_and_the_supplied_correlation_id() {
    let service = StatusService::new(ReleaseInfo {
        version: "2.3.4".into(),
        revision: "example-commit".into(),
    });

    let status = service.status("request-id".into());

    assert_eq!(status.correlation_id, "request-id");
    assert_eq!(status.release.version, "2.3.4");
    assert_eq!(status.release.revision, "example-commit");
}
