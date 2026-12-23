//! Local opt-in MCP entry. It never opens a profile or accepts SQL, paths,
//! connection IDs or network addresses. The sole resource describes this host.
use serde_json::{json, Value};
use std::io::{self, BufRead, Read, Write};

const VERSION: &str = "2025-03-26";
const RESOURCE: &str = "datazen://native/capabilities";
const LIMIT: usize = 65536;

pub(crate) fn serve(mut input: impl BufRead, mut out: impl Write) -> io::Result<()> {
    let mut state = 0;
    let mut buf = Vec::new();
    loop {
        buf.clear();
        if input
            .by_ref()
            .take((LIMIT + 1) as u64)
            .read_until(b'\n', &mut buf)?
            == 0
        {
            return Ok(());
        }
        if buf.len() > LIMIT {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let req = serde_json::from_slice::<Value>(&buf);
        let err = |id: Value, code: i32| json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":match code {-32700=>"Parse error",-32600=>"Invalid request",-32602=>"Invalid params",-32601=>"Method not found",_=>"Not initialized"}}});
        let reply = match req {
            Err(_) => err(Value::Null, -32700),
            Ok(req) if req["jsonrpc"] != "2.0" || !req["method"].is_string() => {
                err(Value::Null, -32600)
            }
            Ok(req) => {
                let method = req["method"].as_str().unwrap_or("");
                let Some(id) = req.get("id") else {
                    if method == "notifications/initialized" && state == 1 {
                        state = 2;
                    }
                    continue;
                };
                if !id.is_string() && !id.is_i64() && !id.is_u64() {
                    err(Value::Null, -32600)
                } else {
                    let result = match method {
                        "initialize"
                            if state == 0
                                && req["params"]["protocolVersion"].is_string()
                                && req["params"]["capabilities"].is_object()
                                && req["params"]["clientInfo"]["name"].is_string()
                                && req["params"]["clientInfo"]["version"].is_string() =>
                        {
                            state = 1;
                            Ok(
                                json!({"protocolVersion":VERSION,"capabilities":{"resources":{}},"serverInfo":{"name":"datazen-native","version":env!("CARGO_PKG_VERSION")}}),
                            )
                        }
                        "initialize" => Err(-32602),
                        "ping" => Ok(json!({})),
                        _ if state != 2 => Err(-32002),
                        "resources/list" => Ok(
                            json!({"resources":[{"uri":RESOURCE,"name":"Native host capabilities","mimeType":"application/json"}]}),
                        ),
                        "resources/read" if req["params"]["uri"] == RESOURCE => Ok(
                            json!({"contents":[{"uri":RESOURCE,"mimeType":"application/json","text":json!({"transport":"stdio","profileAccess":false,"sqlExecution":false}).to_string()}]}),
                        ),
                        "resources/read" => Err(-32602),
                        _ => Err(-32601),
                    };
                    match result {
                        Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
                        Err(code) => err(id.clone(), code),
                    }
                }
            }
        };
        serde_json::to_writer(&mut out, &reply)?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
}

#[cfg(test)]
mod tests {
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
}
