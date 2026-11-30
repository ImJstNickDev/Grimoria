use grimoria_studio::server_address;

#[test]
fn accepts_and_normalizes_a_server_origin() {
    let address = server_address("  HTTPS://Grimoria.Example:443/  ").unwrap();
    assert_eq!(address.as_str(), "https://grimoria.example/");
    let address = server_address("http://[::1]:8080").unwrap();
    assert_eq!(address.as_str(), "http://[::1]:8080/");
}

#[test]
fn rejects_ambiguous_or_privileged_addresses() {
    for input in [
        "",
        "grimoria.example",
        "file:///etc/hosts",
        "tauri://localhost",
        "http://tauri.localhost",
        "https://ipc.localhost",
        "http://user:pass@example.org",
        "https://example.org/campaign",
        "https://example.org/?q=1",
        "https://example.org/#a",
        "http:example.org",
        "https://@example.org",
        "https://example.org\\",
    ] {
        assert!(server_address(input).is_err(), "accepted {input}");
    }
}
