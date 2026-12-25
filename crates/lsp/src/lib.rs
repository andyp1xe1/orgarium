mod handlers;
mod pos;
mod rpc;
mod server;

pub use server::Server;

use std::io::{BufRead, Write};

pub fn run(mut input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
    let mut server = Server::default();
    while let Some(msg) = rpc::read(&mut input)? {
        for out in server.handle(msg) {
            rpc::write(&mut output, &out)?;
        }
        if server.exited() {
            break;
        }
    }
    Ok(())
}
