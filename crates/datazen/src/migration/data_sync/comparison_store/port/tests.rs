use super::*;

fn scope(organization: &str) -> OrganizationScope {
    OrganizationScope::new(OrganizationId::new(organization))
}

#[test]
fn the_bound_root_is_returned_for_its_own_organization() {
    let root = LocalComparisonStorageRoot::new(
        PathBuf::from("/tmp/datazen-sync-comparisons"),
        OrganizationId::new("org-a"),
    );
    assert_eq!(
        root.root_for(&scope("org-a")),
        Some(PathBuf::from("/tmp/datazen-sync-comparisons"))
    );
}

/// CM-05：越组织访问按「不可用」处理，不返回「无权限」。
#[test]
fn another_organization_gets_no_root_instead_of_a_permission_error() {
    let root = LocalComparisonStorageRoot::new(
        PathBuf::from("/tmp/datazen-sync-comparisons"),
        OrganizationId::new("org-a"),
    );
    assert_eq!(root.root_for(&scope("org-b")), None);
}
