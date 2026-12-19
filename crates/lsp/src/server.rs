use crate::handlers;
use lsp_types::{
    DidChangeTextDocumentParams, DidCloseTextDocumentParams, DidOpenTextDocumentParams,
    InitializeParams, Uri,
};
use notebook::Complete;
use org_text::Note;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Default)]
pub struct Server {
    pub(crate) docs: HashMap<String, Note>,
    pub(crate) index: Option<Complete>,
    shutdown: bool,
    exited: bool,
}

impl Server {
    pub fn exited(&self) -> bool {
        self.exited
    }

    pub fn handle(&mut self, msg: Value) -> Vec<Value> {
        let method = msg["method"].as_str().unwrap_or_default().to_owned();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        match msg.get("id").cloned() {
            Some(id) if !method.is_empty() => vec![self.request(id, &method, params)],
            Some(_) => Vec::new(),
            None => self.notify(&method, params),
        }
    }

    fn request(&mut self, id: Value, method: &str, params: Value) -> Value {
        let result = match method {
            "initialize" => parse(params).map(|p| self.initialize(p)),
            "shutdown" => {
                self.shutdown = true;
                Ok(Value::Null)
            }
            _ => handlers::request(self, method, params),
        };
        match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err((code, message)) => json!({
                "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message }
            }),
        }
    }

    fn notify(&mut self, method: &str, params: Value) -> Vec<Value> {
        let uri = match method {
            "textDocument/didOpen" => parse(params).ok().map(|p: DidOpenTextDocumentParams| {
                let doc = p.text_document;
                self.docs.insert(doc.uri.to_string(), Note::new(doc.text));
                doc.uri
            }),
            "textDocument/didChange" => parse(params).ok().map(|p| self.change(p)),
            "textDocument/didClose" => parse(params).ok().map(|p: DidCloseTextDocumentParams| {
                self.docs.remove(p.text_document.uri.as_str());
                p.text_document.uri
            }),
            "textDocument/didSave" => {
                self.rescan();
                None
            }
            "exit" => {
                self.exited = true;
                None
            }
            _ => None,
        };
        uri.map(|u| handlers::diagnostics(self, u))
            .into_iter()
            .collect()
    }

    fn change(&mut self, p: DidChangeTextDocumentParams) -> Uri {
        let uri = p.text_document.uri;
        if let Some(note) = self.docs.get_mut(uri.as_str()) {
            for c in p.content_changes {
                match c.range {
                    Some(r) => {
                        let span = crate::pos::span(note.text(), r);
                        note.replace(span, &c.text);
                    }
                    None => *note = Note::new(c.text),
                }
            }
        }
        uri
    }

    #[allow(deprecated)]
    fn initialize(&mut self, p: InitializeParams) -> Value {
        let root = p
            .workspace_folders
            .and_then(|f| f.into_iter().next().map(|f| f.uri))
            .or(p.root_uri);
        self.index = root.and_then(|u| path(&u)).map(|r| Complete::scan(&r));
        json!({
            "capabilities": {
                "textDocumentSync": { "openClose": true, "change": 2, "save": true },
                "documentSymbolProvider": true,
                "foldingRangeProvider": true,
                "documentFormattingProvider": true,
                "codeActionProvider": true,
                "definitionProvider": true,
            },
            "serverInfo": { "name": "orgarium-lsp", "version": env!("CARGO_PKG_VERSION") },
        })
    }

    fn rescan(&mut self) {
        if let Some(root) = self.index.as_ref().map(|i| i.root().to_path_buf()) {
            self.index = Some(Complete::scan(&root));
        }
    }
}

pub(crate) type Reply = Result<Value, (i32, String)>;

pub(crate) fn parse<T: DeserializeOwned>(params: Value) -> Result<T, (i32, String)> {
    serde_json::from_value(params).map_err(|e| (-32602, e.to_string()))
}

pub(crate) fn path(uri: &Uri) -> Option<std::path::PathBuf> {
    url::Url::parse(uri.as_str()).ok()?.to_file_path().ok()
}

pub(crate) fn uri(path: &std::path::Path) -> Option<Uri> {
    url::Url::from_file_path(path).ok()?.as_str().parse().ok()
}
