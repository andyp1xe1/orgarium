use serde_json::Value;
use std::io::{self, BufRead, Write};

pub fn read(input: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut len = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            len = Some(value.trim().parse().map_err(invalid)?);
        }
    }
    let mut body = vec![0; len.ok_or_else(|| invalid("no Content-Length"))?];
    input.read_exact(&mut body)?;
    serde_json::from_slice(&body).map(Some).map_err(invalid)
}

pub fn write(output: &mut impl Write, msg: &Value) -> io::Result<()> {
    let body = msg.to_string();
    write!(output, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    output.flush()
}

fn invalid(e: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}
