use super::*;

fn request(resource_id: &'static str, action: Action) -> Request<'static> {
    Request {
        principal_id: "user-1",
        resource_type: ResourceType::Connection,
        resource_id,
        action,
    }
}

fn grant(action: Action) -> AclEntry {
    AclEntry {
        subject_type: "user".into(),
        subject_id: "user-1".into(),
        action,
        deny: false,
    }
}

fn deny(action: Action) -> AclEntry {
    AclEntry {
        subject_type: "user".into(),
        subject_id: "user-1".into(),
        action,
        deny: true,
    }
}

/// 求值顺序钉子：deny > grant > 角色基线 > 默认拒绝（§6.1）。
#[test]
fn evaluation_order_is_deny_grant_baseline_default() {
    // 无 ACL：orgMember 对 connection 的 read 命中基线。
    assert_eq!(
        evaluate(Some(Role::OrgMember), &request("c-1", Action::Read), &[]),
        Decision::Allowed,
    );
    // 基线不放行 → 默认拒绝。
    assert_eq!(
        evaluate(Some(Role::OrgMember), &request("c-1", Action::Write), &[]),
        Decision::Denied,
    );
    // ACL grant 越过基线缺口。
    assert_eq!(
        evaluate(
            Some(Role::OrgMember),
            &request("c-1", Action::Write),
            &[grant(Action::Write)],
        ),
        Decision::Allowed,
    );
    // deny 压过基线（orgMember 本可 read）。
    assert_eq!(
        evaluate(
            Some(Role::OrgMember),
            &request("c-1", Action::Read),
            &[deny(Action::Read)],
        ),
        Decision::Denied,
    );
    // deny 压过 grant（同一 action 两条目并存时，deny 优先终止）。
    assert_eq!(
        evaluate(
            Some(Role::OrgAdmin),
            &request("c-1", Action::Write),
            &[grant(Action::Write), deny(Action::Write)],
        ),
        Decision::Denied,
    );
    // grant 不压 deny（顺序恒定）。
    assert_eq!(
        evaluate(
            Some(Role::OrgAdmin),
            &request("c-1", Action::Write),
            &[deny(Action::Write), grant(Action::Write)],
        ),
        Decision::Denied,
    );
}

#[test]
fn entries_of_other_subjects_do_not_match() {
    let other_user = AclEntry {
        subject_type: "user".into(),
        subject_id: "user-2".into(),
        action: Action::Write,
        deny: false,
    };
    let service = AclEntry {
        subject_type: "serviceAccount".into(),
        subject_id: "user-1".into(),
        action: Action::Write,
        deny: false,
    };
    // 别人的 grant 不放行我；serviceAccount 主体随 §6.4 切片进入求值。
    assert_eq!(
        evaluate(
            Some(Role::OrgMember),
            &request("c-1", Action::Write),
            &[other_user, service],
        ),
        Decision::Denied,
    );
}

#[test]
fn missing_role_is_not_visible() {
    assert_eq!(
        evaluate(None, &request("c-1", Action::Read), &[grant(Action::Read)]),
        Decision::NotVisible,
        "无 membership 的主体：连 ACL grant 也不可见（404 语义）"
    );
}
