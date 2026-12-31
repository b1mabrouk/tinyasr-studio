fn main() {
    #[cfg(target_os = "windows")]
    {
        if std::path::Path::new("assets/icon.ico").exists() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/icon.ico");
            res.set("ProductName", "TinyASR Studio");
            res.set(
                "FileDescription",
                "Offline Speech-to-Text Studio powered by tinyasr",
            );
            let _ = res.compile();
        }
    }
}
