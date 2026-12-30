//! Only shows which uninstaller Doca would use for each program; opens none.
fn main() {
    for a in doca_apps::enumerate_all().iter().filter(|a| !a.of_windows_ui()) {
        println!("{} => {:?}", a.name, doca_apps::uninstaller(a));
    }
}
