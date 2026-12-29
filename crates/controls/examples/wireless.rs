//! Mostra o que se vê de Wi-Fi e Bluetooth. Não liga, desliga nem conecta nada.
fn main() {
    let c = doca_controls::read();
    println!("{:#?}\n{:#?}", c.wifi, c.bluetooth);
}
