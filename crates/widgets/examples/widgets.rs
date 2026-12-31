//! `widgets <seconds> [dark|light|dots] [front|joined]`: the six widgets that come with Doca on the real screen, with made-up data.
//! Drag them, click with the right button. Closes by itself and saves nothing.
use doca_types::*;
use doca_widgets::{models, Data, Desk, Item, Manner, WidgetAction};
use smooth_compose::Gfx;
use smooth_shapes::color::{rgb, Look};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn main() -> Result<()> {
    let arg = |i| std::env::args().nth(i);
    let seconds = arg(1).and_then(|s| s.parse().ok()).unwrap_or(60);
    let kind = arg(2).unwrap_or_default();
    let _queue = unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?
    };
    if kind == "dots" {
        Look::wear(Some(Look { accent: rgb(0xdc1f3a), tint: Some((rgb(0x0c0c0c), rgb(0x0c0c0c))), strength: 0.9 }));
    }
    let gfx = Rc::new(Gfx::new()?);
    let said = Rc::new(RefCell::new(vec![]));
    let s = said.clone();
    let theme = if kind == "light" { Theme::Light } else { Theme::IsDark };
    let manner = Manner { appearance: Appearance { theme, ..Default::default() }, texture: if kind == "dots" { Texture::Dots } else { Texture::Smooth } };
    let sample = Data::sample();
    let desk = Desk::new(&gfx, manner, sample.status.clone(), None, Rc::new(move |a| s.borrow_mut().push(a)))?;
    let mut items: Vec<Item> = models::all()
        .into_iter()
        .enumerate()
        .filter_map(|(i, p)| Item::new(&Placed { key: i as u32 + 2, item: p.info.id.clone(), full: true, leaves_doca: false, options: BTreeMap::new() }, p))
        .collect();
    let mut board = Board::default();
    desk.show(items.clone(), &board);
    desk.data(|d| *d = sample);
    if arg(3).is_some() {
        said.take().into_iter().for_each(|a| {
            if let WidgetAction::Blocks(b) = a {
                board = b
            }
        });
        if arg(3).as_deref() == Some("joined") {
            let along = Along { align: Align::Start, off: 0 };
            for (key, to, flank) in [(3, 2, Flank::Below), (4, 3, Flank::Below), (5, 3, Flank::Left)] {
                board.0.iter_mut().filter(|b| b.key == key).for_each(|b| b.place = Place::Held { to, flank, along });
            }
        }
        board.0.iter_mut().for_each(|b| b.below = false);
        desk.show(items.clone(), &board);
    }
    let start = Instant::now();
    let mut msg = MSG::default();
    unsafe { SetTimer(None, 0, 200, None) };
    while start.elapsed() < Duration::from_secs(seconds) && unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        let _ = unsafe { TranslateMessage(&msg) };
        unsafe { DispatchMessageW(&msg) };
        for a in said.take() {
            match a {
                WidgetAction::Blocks(b) => board = b,
                WidgetAction::Form(k, full) => items.iter_mut().filter(|i| i.key == k).for_each(|i| i.full = full),
                WidgetAction::Leaves(k, on) => items.iter_mut().filter(|i| i.key == k).for_each(|i| i.leaves_doca = on),
                WidgetAction::Option(k, id, on) => items.iter_mut().filter(|i| i.key == k).for_each(|i| _ = i.options.insert(id.clone(), on)),
                WidgetAction::Removed(k) => items.retain(|i| i.key != k),
                other => println!("{other:?}"),
            }
            desk.show(items.clone(), &board);
        }
    }
    Ok(())
}
