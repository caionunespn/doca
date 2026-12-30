//! A glass pane whose edges are expressions. Compose's `Glass` only takes numbers, and the icon island needs its edge
//! to come from the same math that moves the icons, in the same frame.
use smooth_compose::effect::Effect;
use smooth_compose::glass::{fade, ui_color};
use smooth_compose::{Backdrop, Gfx, GlassStyle};
use smooth_shapes::color::{Color, Palette};
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Composition::*;
use windows_numerics::Vector2;

pub struct Pane {
    pub root: ContainerVisual,
    /// With origin at the pane's corner; not clipped by it.
    pub contents: ContainerVisual,
    /// In the same place, but only what is inside the pane shows.
    pub window: ContainerVisual,
    /// Its numbers: x, y, w, h, r and c, which the expressions call `g`.
    pub props: CompositionPropertySet,
    ink: SpriteVisual,
    plate: [Visual; 3],
}

fn gradient(c: &Compositor, palette_colors: [Color; 2]) -> Result<CompositionLinearGradientBrush> {
    let b = c.CreateLinearGradientBrush()?;
    b.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
    b.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
    for (i, color) in palette_colors.into_iter().enumerate() {
        b.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(i as f32, ui_color(color))?)?;
    }
    Ok(b)
}

impl Pane {
    /// The pane's position is expressions over `g` (the pane's numbers) and `l` (the lens). `area` is the dock's and
    /// `screen`, the monitor height; `dx` says how far whatever contains the pane is shifted sideways, and `top_y`,
    /// downward.
    #[allow(clippy::too_many_arguments)]
    pub fn fresh(gfx: &Rc<Gfx>, area: (f32, f32), screen: f32, dx: &str, top_y: &str, [x, y, w, h]: [&str; 4], lens: &CompositionPropertySet, style_of: &GlassStyle, p: &Palette) -> Result<Pane> {
        let c = &gfx.compositor;
        let props = c.CreatePropertySet()?;
        for n in [h!("x"), h!("y"), h!("w"), h!("h"), h!("r"), h!("c"), h!("o"), h!("f"), h!("i"), h!("m"), h!("n"), h!("e"), h!("d"), h!("p")] {
            props.InsertScalar(n, 0.0)?;
        }
        let turns_on = |o: &CompositionObject, name: &HSTRING, f: String| -> Result<()> {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(f))?;
            e.SetReferenceParameter(h!("g"), &props)?;
            e.SetReferenceParameter(h!("l"), lens)?;
            o.StartAnimation(name, &e)
        };
        let all_things = Vector2 { X: area.0, Y: area.1 };
        // Half a pixel inward puts the 1 px stroke entirely on one line.
        let outline = |inside: f32| -> Result<CompositionRoundedRectangleGeometry> {
            let g = c.CreateRoundedRectangleGeometry()?;
            let o: CompositionObject = g.cast()?;
            turns_on(&o, h!("Offset"), format!("Vector2({x} + {inside}, {y} + {inside})"))?;
            turns_on(&o, h!("Size"), format!("Vector2(Max({w} - 2 * {inside}, 0), Max({h} - 2 * {inside}, 0))"))?;
            turns_on(&o, h!("CornerRadius"), format!("Vector2(g.r - {inside}, g.r - {inside})"))?;
            Ok(g)
        };

        let root = c.CreateContainerVisual()?;
        let shade = c.CreateSpriteVisual()?;
        let r = style_of.shadow_reach;
        shade.SetBrush(&style_of.shadow)?;
        turns_on(&shade.cast()?, h!("Offset"), format!("Vector3({x} - {r}, {y} - {r} + {}, 0)", (r * 0.18).round()))?;
        turns_on(&shade.cast()?, h!("Size"), format!("Vector2({w} + {}, {h} + {})", r * 2.0, r * 2.0))?;

        let body = c.CreateContainerVisual()?;
        body.SetSize(all_things)?;
        body.SetClip(&c.CreateGeometricClipWithGeometry(&outline(0.0)?)?)?;
        let behind: CompositionBrush = match &style_of.backdrop {
            Backdrop::Live => {
                let source = CompositionEffectSourceParameter::Create(h!("atras"))?;
                let effect_fn = Effect::saturation(source.cast::<IGraphicsEffectSource>()?, if p.dark { 1.55 } else { 1.35 });
                let b = c.CreateEffectFactory(&effect_fn)?.CreateBrush()?;
                b.SetSourceParameter(h!("atras"), &c.CreateHostBackdropBrush()?)?;
                b.cast()?
            }
            Backdrop::Wallpaper(b) => b.clone(),
            Backdrop::Solid => c.CreateColorBrushWithColor(ui_color(p.solid))?.cast()?,
        };
        // The wallpaper doesn't move with the pane: the pane is what passes over it.
        let stopped = matches!(style_of.backdrop, Backdrop::Wallpaper(_));
        let mut ink = None;
        for (i, (b, stopped)) in [(behind, stopped), (gradient(c, [p.tint.0, p.tint.1])?.cast()?, false)].into_iter().enumerate() {
            let v = c.CreateSpriteVisual()?;
            v.SetBrush(&b)?;
            body.Children()?.InsertAtTop(&v)?;
            if i == 1 {
                ink = Some(v.clone());
            }
            if stopped {
                v.SetSize(Vector2 { X: area.0, Y: screen })?;
                turns_on(&v.cast()?, h!("Offset"), format!("Vector3(-{dx}, -{top_y}, 0)"))?;
                continue;
            }
            turns_on(&v.cast()?, h!("Offset"), format!("Vector3({x}, {y}, 0)"))?;
            turns_on(&v.cast()?, h!("Size"), format!("Vector2({w}, {h})"))?;
        }
        let ink = ink.expect("tint layer created");

        let border = c.CreateShapeVisual()?;
        border.SetSize(all_things)?;
        let dash = c.CreateSpriteShapeWithGeometry(&outline(0.5)?)?;
        dash.SetStrokeThickness(1.0)?;
        let light_value = if p.dark { 0.30 } else { 0.95 };
        dash.SetStrokeBrush(&gradient(c, if p.is_contrast { [p.rim; 2] } else { [p.rim.alpha(light_value), p.rim.alpha(light_value * 0.35)] })?)?;
        border.Shapes()?.Append(&dash)?;

        let contents = c.CreateContainerVisual()?;
        turns_on(&contents.cast()?, h!("Offset"), format!("Vector3({x}, {y}, 0)"))?;
        let window = c.CreateContainerVisual()?;
        turns_on(&window.cast()?, h!("Size"), format!("Vector2({w}, {h})"))?;
        window.SetClip(&c.CreateInsetClip()?)?;
        contents.Children()?.InsertAtTop(&window)?;
        let children = root.Children()?;
        let plate = [shade.cast::<Visual>()?, body.cast()?, border.cast()?];
        for v in plate.iter().chain([&contents.cast()?]) {
            children.InsertAtTop(v)?;
        }
        Ok(Pane { root, contents, window, props, ink, plate })
    }

    /// How much of the glass is visible; the content stays.
    pub fn vanish(&self, opacity: f32, time: Duration) -> Result<()> {
        self.plate.iter().try_for_each(|v| fade(v, None, opacity, time, Duration::ZERO))
    }

    pub fn tint_with(&self, c: &Compositor, p: &Palette) -> Result<()> {
        self.ink.SetBrush(&gradient(c, [p.tint.0, p.tint.1])?)
    }
}
