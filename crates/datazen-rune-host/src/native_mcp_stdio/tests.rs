use super::*;
#[test]
fn scoped_session() {
    let req =
        |id, method, params| json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
    let init = json!({"protocolVersion":VERSION,"capabilities":{},"clientInfo":{"name":"test","version":"1"}});
    let lines = [
        req(1, "resources/list", json!({})),
        req(2, "initialize", init),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        req(3, "resources/list", json!({})),
        req(4, "resources/read", json!({"uri":RESOURCE})),
        req(5, "resources/read", json!({"uri":"file:///secret"})),
        req(6, "tools/call", json!({"name":"execute"})),
    ];
    let data = lines
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    let mut out = Vec::new();
    serve(data.as_bytes(), &mut out).unwrap();
    let rows = std::str::from_utf8(&out)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[0]["error"]["code"], -32002);
    assert_eq!(rows[1]["result"]["capabilities"], json!({"resources":{}}));
    assert_eq!(rows[2]["result"]["resources"][0]["uri"], RESOURCE);
    assert!(rows[3]["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("profileAccess"));
    assert_eq!(rows[4]["error"]["code"], -32602);
    assert_eq!(rows[5]["error"]["code"], -32601);
}
#[test]
fn oversized_frame_closes_without_echo() {
    let mut out = Vec::new();
    assert!(serve(&vec![b'x'; LIMIT + 1][..], &mut out).is_err());
    assert!(out.is_empty());
}
