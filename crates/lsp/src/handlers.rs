use crate::pos;
use crate::server::{Reply, Server, parse, path, uri};
use lsp_types::{
    CodeActionParams, Diagnostic, DiagnosticSeverity, DocumentFormattingParams,
    DocumentSymbolParams, FoldingRangeParams, GotoDefinitionParams, Location, NumberOrString,
    Position, Range, SymbolKind, TextEdit, Uri,
};
use notebook::{LinkTarget, Place};
use org_model::Moment;
use org_text::Note;
use org_tools::Section;
use serde_json::{Value, json};
use std::collections::HashMap;

pub fn request(server: &Server, method: &str, params: Value) -> Reply {
    match method {
        "textDocument/documentSymbol" => {
            let p: DocumentSymbolParams = parse(params)?;
            let note = note(server, &p.text_document.uri)?;
            Ok(json!(symbols(note, &org_tools::outline(note))))
        }
        "textDocument/foldingRange" => {
            let p: FoldingRangeParams = parse(params)?;
            let note = note(server, &p.text_document.uri)?;
            Ok(json!(folds(note)))
        }
        "textDocument/formatting" => {
            let p: DocumentFormattingParams = parse(params)?;
            let note = note(server, &p.text_document.uri)?;
            Ok(json!(edits(note, org_tools::format(note))))
        }
        "textDocument/codeAction" => {
            let p: CodeActionParams = parse(params)?;
            Ok(json!(actions(server, p)?))
        }
        "textDocument/definition" => {
            let p: GotoDefinitionParams = parse(params)?;
            Ok(json!(definition(server, p)?))
        }
        _ => Err((-32601, format!("{method} is not handled"))),
    }
}

pub fn diagnostics(server: &Server, uri: Uri) -> Value {
    let found = server.docs.get(uri.as_str()).map(|note| {
        org_tools::lint(note)
            .into_iter()
            .map(|f| Diagnostic {
                range: pos::range(note.text(), f.range),
                severity: Some(DiagnosticSeverity::WARNING),
                code: Some(NumberOrString::String(f.rule.to_owned())),
                source: Some("orgarium".to_owned()),
                message: f.message,
                ..Diagnostic::default()
            })
            .collect::<Vec<_>>()
    });
    json!({
        "jsonrpc": "2.0",
        "method": "textDocument/publishDiagnostics",
        "params": { "uri": uri, "diagnostics": found.unwrap_or_default() },
    })
}

fn note<'a>(server: &'a Server, uri: &Uri) -> Result<&'a Note, (i32, String)> {
    server
        .docs
        .get(uri.as_str())
        .ok_or_else(|| (-32602, format!("{} is not open", uri.as_str())))
}

fn symbols(note: &Note, sections: &[Section]) -> Vec<Value> {
    sections
        .iter()
        .map(|s| {
            json!({
                "name": if s.title.is_empty() { "(untitled)" } else { &s.title },
                "detail": s.keyword,
                "kind": SymbolKind::NAMESPACE,
                "range": pos::range(note.text(), s.range.clone()),
                "selectionRange": pos::range(note.text(), s.heading.clone()),
                "children": symbols(note, &s.children),
            })
        })
        .collect()
}

fn folds(note: &Note) -> Vec<Value> {
    org_tools::folds(note)
        .into_iter()
        .map(|r| {
            let end = note.text()[..r.end].trim_end_matches('\n').len();
            (
                pos::position(note.text(), r.start).line,
                pos::position(note.text(), end).line,
            )
        })
        .filter(|(start, end)| end > start)
        .map(|(start, end)| json!({ "startLine": start, "endLine": end }))
        .collect()
}

fn edits(note: &Note, edits: Vec<org_tools::Edit>) -> Vec<TextEdit> {
    edits
        .into_iter()
        .map(|e| TextEdit {
            range: pos::range(note.text(), e.range),
            new_text: e.text,
        })
        .collect()
}

fn actions(server: &Server, p: CodeActionParams) -> Result<Vec<Value>, (i32, String)> {
    let uri = p.text_document.uri;
    let note = note(server, &uri)?;
    let at = pos::offset(note.text(), p.range.start);
    Ok(org_tools::actions(note, at, now())
        .into_iter()
        .map(|(action, edit)| {
            let changes = HashMap::from([(uri.to_string(), edits(note, vec![edit]))]);
            json!({
                "title": action.title(),
                "kind": "refactor.rewrite",
                "edit": { "changes": changes },
            })
        })
        .collect())
}

fn definition(server: &Server, p: GotoDefinitionParams) -> Result<Option<Location>, (i32, String)> {
    let at = p.text_document_position_params;
    let note = note(server, &at.text_document.uri)?;
    let offset = pos::offset(note.text(), at.position);
    let Some(target) = org_tools::link_at(note, offset) else {
        return Ok(None);
    };
    let from = path(&at.text_document.uri).unwrap_or_default();
    let place = match notebook::parse_link(&target, &from) {
        Some(LinkTarget::Id(id)) => server.index.as_ref().and_then(|index| {
            let file = index.lookup_id(&id)?.to_path_buf();
            let text = notebook::read_text(&file).ok()?.0;
            let at = match notebook::locate(&org_syntax::parse(&text), &id)? {
                Place::Note => 0,
                Place::Heading(i) => Note::new(text.as_str()).block(i)?.1.start,
            };
            Some((file, pos::position(&text, at)))
        }),
        Some(LinkTarget::File { path, .. }) => Some((path, Position::default())),
        _ => None,
    };
    Ok(place.and_then(|(file, start)| {
        Some(Location {
            uri: uri(&file)?,
            range: Range { start, end: start },
        })
    }))
}

fn now() -> Moment {
    let now = chrono::Local::now().naive_local();
    Moment {
        date: now.date(),
        time: Some(now.time()),
        until: None,
    }
}
