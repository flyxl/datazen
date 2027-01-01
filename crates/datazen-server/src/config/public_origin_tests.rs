use super::parse_bare_origin;

#[test]
fn validates_bare_http_and_https_origins_including_ports_and_ipv6() {
    for (configured, browser) in [
        ("http://127.0.0.1:18776", "http://127.0.0.1:18776"),
        (
            "https://db.example.test:9443",
            "https://db.example.test:9443",
        ),
        ("https://[2001:db8::1]:9443", "https://[2001:db8::1]:9443"),
        ("https://DB.example.test:443", "https://db.example.test"),
    ] {
        assert_eq!(parse_bare_origin(configured).as_deref(), Some(browser));
    }
}

#[test]
fn rejects_non_origins_before_normalization() {
    for configured in [
        "ftp://db.example.test",
        "http://",
        "/relative",
        "https:///db.example.test",
        "https://db.example.test/",
        "https://db.example.test/path",
        "https://db.example.test?key=value",
        "https://db.example.test#fragment",
        "https://user:password@db.example.test",
        "https://db.example.test\\other",
        "https://db%2fexample.test",
        "https://db.example.test:",
        "https://db.example.test:0",
        "https://db.example.test:65536",
        "https://[invalid-ipv6]",
        "https://db\texample.test",
        "\nhttps://db.example.test",
        "https://db.example.test\r",
    ] {
        assert!(parse_bare_origin(configured).is_none(), "{configured:?}");
    }
}
