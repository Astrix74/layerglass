use super::*;

#[test]
fn roots_keep_the_projects_and_arrays_original_order_and_ignore_wrong_types() {
    let json = r#"{"local-projects":{
        "z":{"rootPaths":[null,"/z1",4,"/z2",{"nested":"/wrong"}]},
        "bad":false,
        "a":{"metadata":[{"rootPaths":["/ignored"]}],"rootPaths":"bad"},
        "z":{"rootPaths":[true,"/duplicate-id"]},
        "b":{"rootPaths":["/old"],"rootPaths":["/b",["/ignored"],-1.4]}
    }}"#;
    assert_eq!(
        read_folders(json.as_bytes()).unwrap(),
        ["/z1", "/z2", "/duplicate-id", "/b"].map(PathBuf::from)
    );
}

#[test]
fn the_final_project_table_wins_and_trailing_invalid_json_invalidates_the_whole_list() {
    let json = r#"{"local-projects":{"one":{"rootPaths":["/old"]}},"local-projects":{"two":{"rootPaths":["/new"]}}}"#;
    assert_eq!(
        read_folders(json.as_bytes()).unwrap(),
        [PathBuf::from("/new")]
    );
    assert!(read_folders(format!("{json} garbage").as_bytes()).is_none());
    assert!(read_folders(br#"{"local-projects":{},"drafts":"unfinished"#.as_slice()).is_none());
}
