use super::*;

#[test]
fn hosts_drop_everything_but_the_name() {
    assert_eq!(
        text::host_of_url("https://open.bigmodel.cn/api/anthropic").as_deref(),
        Some("open.bigmodel.cn")
    );
    assert_eq!(
        text::host_of_url("http://user:secret@Proxy.local:8080/v1").as_deref(),
        Some("proxy.local")
    );
    assert_eq!(
        text::host_of_url("https://[::1]:4000").as_deref(),
        Some("::1")
    );
    assert_eq!(
        text::host_of_url("gateway.internal").as_deref(),
        Some("gateway.internal")
    );
    assert_eq!(text::host_of_url("https://"), None);
}

#[test]
fn switches_follow_the_value() {
    assert!(truthy("1"));
    assert!(truthy("true"));
    assert!(!truthy("0"));
    assert!(!truthy("FALSE"));
    assert!(!truthy(" "));
}
