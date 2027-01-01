use super::*;

const ALL_ACTIONS: [Action; 7] = [
    Action::Read,
    Action::Execute,
    Action::Write,
    Action::Cancel,
    Action::Download,
    Action::Subscribe,
    Action::Admin,
];

const DB_RESOURCE_TYPES: [ResourceType; 6] = [
    ResourceType::Connection,
    ResourceType::Session,
    ResourceType::Execution,
    ResourceType::Job,
    ResourceType::Artifact,
    ResourceType::Stream,
];

/// 基线矩阵逐格钉住（调整矩阵 = 改授权基线 = 改本测试）。
#[test]
fn the_baseline_matrix_is_pinned_cell_by_cell() {
    // orgAdmin：全格。
    for resource in DB_RESOURCE_TYPES {
        for action in ALL_ACTIONS {
            assert!(
                Role::OrgAdmin.allows(resource, action),
                "orgAdmin must allow {action:?} on {resource:?}"
            );
        }
    }
    // orgMember：日常使用基线。
    assert!(Role::OrgMember.allows(ResourceType::Connection, Action::Read));
    assert!(Role::OrgMember.allows(ResourceType::Connection, Action::Execute));
    assert!(!Role::OrgMember.allows(ResourceType::Connection, Action::Write));
    assert!(!Role::OrgMember.allows(ResourceType::Connection, Action::Admin));
    assert!(Role::OrgMember.allows(ResourceType::Job, Action::Read));
    assert!(Role::OrgMember.allows(ResourceType::Job, Action::Cancel));
    assert!(!Role::OrgMember.allows(ResourceType::Job, Action::Execute));
    assert!(Role::OrgMember.allows(ResourceType::Artifact, Action::Download));
    assert!(Role::OrgMember.allows(ResourceType::Stream, Action::Subscribe));
    assert!(!Role::OrgMember.allows(ResourceType::Wapp, Action::Write));
    // connectionOwner：写自己的连接配置，不触 admin。
    assert!(Role::ConnectionOwner.allows(ResourceType::Connection, Action::Write));
    assert!(!Role::ConnectionOwner.allows(ResourceType::Connection, Action::Admin));
    assert!(Role::ConnectionOwner.allows(ResourceType::Session, Action::Cancel));
    assert!(!Role::ConnectionOwner.allows(ResourceType::Job, Action::Read));
    // connectionViewer：只读。
    assert!(Role::ConnectionViewer.allows(ResourceType::Connection, Action::Read));
    assert!(!Role::ConnectionViewer.allows(ResourceType::Connection, Action::Execute));
    // jobOperator：任务三件套。
    assert!(Role::JobOperator.allows(ResourceType::Job, Action::Cancel));
    assert!(Role::JobOperator.allows(ResourceType::Execution, Action::Execute));
    assert!(!Role::JobOperator.allows(ResourceType::Connection, Action::Write));
    // auditor：全资源只读。
    for resource in DB_RESOURCE_TYPES {
        assert!(Role::Auditor.allows(resource, Action::Read));
        for action in ALL_ACTIONS {
            if !matches!(action, Action::Read) {
                assert!(
                    !Role::Auditor.allows(resource, action),
                    "auditor must not {action:?} on {resource:?}"
                );
            }
        }
    }
}

/// 词表与 v5 CHECK 逐字一致（漂移 = 授权行写不进/读不出）。
#[test]
fn vocabularies_match_the_v5_check_literals() {
    assert_eq!(Role::OrgAdmin.as_str(), "orgAdmin");
    assert_eq!(Role::ConnectionOwner.as_str(), "connectionOwner");
    assert_eq!(Role::JobOperator.as_str(), "jobOperator");
    assert_eq!(Action::Subscribe.as_str(), "subscribe");
    for action in ALL_ACTIONS {
        assert_eq!(Action::from_db(action.as_str()), Some(action));
    }
    for resource in DB_RESOURCE_TYPES {
        assert_eq!(ResourceType::from_db(resource.as_str()), Some(resource));
        assert!(resource.acl_allowed());
    }
    assert_eq!(ResourceType::from_db("wapp"), Some(ResourceType::Wapp));
    assert!(!ResourceType::Wapp.acl_allowed(), "ACL 表不承载 wapp");
    assert_eq!(Action::from_db("all"), None);
    assert_eq!(Role::from_db("superAdmin"), None);
}
