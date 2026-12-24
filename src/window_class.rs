/// Cores on separate ports own separate native windows.
pub fn name(port: u16) -> String {
    if port == 18800 { "utatane-window".into() } else { format!("utatane-window-{port}") }
}
