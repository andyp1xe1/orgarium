fn main() -> std::io::Result<()> {
    org_lsp::run(std::io::stdin().lock(), std::io::stdout().lock())
}
