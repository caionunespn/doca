//! Shows what is visible of Wi-Fi and Bluetooth. Doesn't turn on, turn off or connect anything.
fn main() {
    let c = doca_controls::read();
    println!("{:#?}\n{:#?}", c.wifi, c.bluetooth);
}
