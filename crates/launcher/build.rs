fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resources = winres::WindowsResource::new();
        resources.set_icon("../../assets/claude-accounts.ico");
        resources
            .compile()
            .expect("failed to embed the Claude Accounts icon");
    }
}
