fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Bing Auto Search");
        res.set("FileDescription", "Bing Auto Search - Smart Microsoft Rewards Companion");
        res.compile().expect("Failed to compile Windows icon resource");
    }
}
