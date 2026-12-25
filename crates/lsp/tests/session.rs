use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read};

fn frame(messages: &[Value]) -> Vec<u8> {
    let mut out = Vec::new();
    for m in messages {
        let body = m.to_string();
        out.extend(format!("Content-Length: {}\r\n\r\n{body}", body.len()).into_bytes());
    }
    out
}

fn unframe(bytes: &[u8]) -> Vec<Value> {
    let mut input = BufReader::new(bytes);
    let mut out = Vec::new();
    loop {
        let mut header = String::new();
        if input.read_line(&mut header).unwrap() == 0 {
            return out;
        }
        let len: usize = header["Content-Length: ".len()..].trim().parse().unwrap();
        input.read_line(&mut String::new()).unwrap();
        let mut body = vec![0; len];
        input.read_exact(&mut body).unwrap();
        out.push(serde_json::from_slice(&body).unwrap());
    }
}

fn request(id: u32, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

fn notify(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

fn reply(out: &[Value], id: u32) -> &Value {
    &out.iter().find(|m| m["id"] == id).expect("a reply")["result"]
}

#[test]
fn an_editor_session_reads_outlines_formats_acts_and_follows_id_links() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(
        root.join("target.org"),
        "#+title: Target\n* Here\n:PROPERTIES:\n:ID: abc\n:END:\n",
    )
    .unwrap();
    let root_uri = url::Url::from_directory_path(&root).unwrap().to_string();
    let uri = url::Url::from_file_path(root.join("open.org"))
        .unwrap()
        .to_string();
    let text = "* \u{1F600} Top\n| a |bb|\n** Sub [[id:abc][go]]\n#+begin_quote\n";
    let doc = json!({ "uri": uri });
    let input = frame(&[
        request(
            1,
            "initialize",
            json!({ "capabilities": {}, "rootUri": root_uri }),
        ),
        notify("initialized", json!({})),
        notify(
            "textDocument/didOpen",
            json!({
                "textDocument": { "uri": uri, "languageId": "org", "version": 1, "text": text }
            }),
        ),
        request(
            2,
            "textDocument/documentSymbol",
            json!({ "textDocument": doc }),
        ),
        request(
            3,
            "textDocument/formatting",
            json!({
                "textDocument": doc, "options": { "tabSize": 2, "insertSpaces": true }
            }),
        ),
        request(
            4,
            "textDocument/codeAction",
            json!({
                "textDocument": doc, "context": { "diagnostics": [] },
                "range": { "start": { "line": 0, "character": 5 }, "end": { "line": 0, "character": 5 } }
            }),
        ),
        request(
            5,
            "textDocument/definition",
            json!({
                "textDocument": doc, "position": { "line": 2, "character": 18 }
            }),
        ),
        notify(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": 2 },
                "contentChanges": [{
                    "range": { "start": { "line": 0, "character": 5 }, "end": { "line": 0, "character": 8 } },
                    "text": "Renamed"
                }]
            }),
        ),
        request(
            6,
            "textDocument/documentSymbol",
            json!({ "textDocument": doc }),
        ),
        request(7, "shutdown", Value::Null),
        notify("exit", Value::Null),
    ]);
    let mut output = Vec::new();
    org_lsp::run(input.as_slice(), &mut output).unwrap();
    let out = unframe(&output);

    assert_eq!(
        reply(&out, 1)["capabilities"]["textDocumentSync"]["change"],
        2
    );

    let diagnostics = out
        .iter()
        .find(|m| m["method"] == "textDocument/publishDiagnostics")
        .unwrap();
    assert_eq!(diagnostics["params"]["diagnostics"][0]["code"], "unclosed");
    assert_eq!(
        diagnostics["params"]["diagnostics"][0]["range"]["start"]["line"],
        3
    );

    let top = &reply(&out, 2)[0];
    assert_eq!(top["name"], "\u{1F600} Top");
    assert_eq!(top["children"][0]["name"], "Sub go");

    assert_eq!(reply(&out, 3)[0]["newText"], " bb ");

    let titles: Vec<&str> = reply(&out, 4)
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["title"].as_str().unwrap())
        .collect();
    assert!(titles.contains(&"Next TODO state"), "{titles:?}");
    let todo = &reply(&out, 4)[0]["edit"]["changes"][&uri][0];
    assert_eq!(
        (
            todo["range"]["start"]["character"].as_u64(),
            todo["newText"].as_str()
        ),
        (Some(2), Some("TODO "))
    );

    let target = reply(&out, 5);
    assert!(
        target["uri"].as_str().unwrap().ends_with("target.org"),
        "{target}"
    );
    assert_eq!(target["range"]["start"]["line"], 1);

    assert_eq!(reply(&out, 6)[0]["name"], "\u{1F600} Renamed");
}
