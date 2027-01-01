use super::*;

#[test]
fn orders_typed_dependency_chain_and_stabilizes_independent_nodes() {
    let chain = [
        "type:status",
        "table:public.orders",
        "fk:orders_user",
        "view:v",
    ];
    let mut graph = DependencyGraph::new();
    for node in chain
        .iter()
        .copied()
        .chain(["table:public.users", "routine:f"])
    {
        graph.add_node(node).unwrap();
    }
    graph.add_dependency(&chain[0], &chain[1]).unwrap();
    graph.add_dependency(&chain[1], &chain[2]).unwrap();
    graph.add_dependency(&chain[2], &chain[3]).unwrap();

    let order = graph.topological_order().unwrap();
    assert!(
        order.iter().position(|node| *node == chain[0]).unwrap()
            < order.iter().position(|node| *node == chain[1]).unwrap()
    );
    assert!(
        order.iter().position(|node| *node == chain[1]).unwrap()
            < order.iter().position(|node| *node == chain[2]).unwrap()
    );
    assert!(
        order.iter().position(|node| *node == chain[2]).unwrap()
            < order.iter().position(|node| *node == chain[3]).unwrap()
    );
    assert_eq!(order, graph.topological_order().unwrap());
}

#[test]
fn rejects_duplicate_missing_self_and_cross_cycle_dependencies() {
    let mut graph = DependencyGraph::new();
    graph.add_node("view:a").unwrap();
    assert_eq!(
        graph.add_node("view:a"),
        Err(DependencyGraphError::DuplicateIdentity("view:a"))
    );
    assert_eq!(
        graph.add_dependency(&"view:a", &"view:missing"),
        Err(DependencyGraphError::MissingIdentity {
            prerequisite: "view:a",
            dependent: "view:missing",
        })
    );
    assert_eq!(
        graph.add_dependency(&"view:a", &"view:a"),
        Err(DependencyGraphError::SelfDependency("view:a"))
    );
    graph.add_node("view:b").unwrap();
    graph.add_dependency(&"view:a", &"view:b").unwrap();
    graph.add_dependency(&"view:b", &"view:a").unwrap();
    assert!(matches!(
        graph.topological_order(),
        Err(DependencyGraphError::Cycle(nodes)) if nodes == vec!["view:a", "view:b"]
    ));
}

#[test]
fn rollback_is_the_reverse_apply_order_only_with_complete_renderer_output() {
    let mut graph = DependencyGraph::new();
    for node in ["table:a", "view:b"] {
        graph.add_node(node).unwrap();
    }
    graph.add_dependency(&"table:a", &"view:b").unwrap();
    let apply = graph.topological_order().unwrap();
    let complete = ["table:a", "view:b"].into_iter().collect();
    assert_eq!(
        graph.rollback_order(&apply, &complete).unwrap(),
        vec!["view:b", "table:a"]
    );
    let incomplete = ["table:a"].into_iter().collect();
    assert_eq!(
        graph.rollback_order(&apply, &incomplete),
        Err(DependencyGraphError::MissingRollback(vec!["view:b"]))
    );
    assert_eq!(
        graph.rollback_order(&["view:b", "table:a"], &complete),
        Err(DependencyGraphError::InvalidApplyOrder)
    );
}
