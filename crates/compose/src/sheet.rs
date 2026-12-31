//! One glass for several blocks put together: any outline made of straight sides, with rounded corners. It doesn't
//! change shape; another outline is another sheet.
use crate::effect::Effect;
use crate::glass::{ui_color, Backdrop, GlassStyle};
use crate::Gfx;
use smooth_shapes::color::Palette;
use smooth_shapes::Rect;
use std::rc::Rc;
use windows::core::*;
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct Drawn(ID2D1Geometry);
impl IGeometrySource2D_Impl for Drawn_Impl {}
impl IGeometrySource2DInterop_Impl for Drawn_Impl {
    fn GetGeometry(&self) -> Result<ID2D1Geometry> {
        Ok(self.0.clone())
    }
    fn TryGetGeometryUsingFactory(&self, _: Ref<ID2D1Factory>) -> Result<ID2D1Geometry> {
        Ok(self.0.clone())
    }
}

pub type Loop = Vec<(f32, f32)>;

/// For each corner: where the curve starts, where it ends, its radius and whether it turns right.
fn corners(p: &[(f32, f32)], radius: f32) -> Vec<((f32, f32), (f32, f32), f32, bool)> {
    let n = p.len();
    (0..n)
        .map(|i| {
            let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            let long = |u: (f32, f32), v: (f32, f32)| (u.0 - v.0).hypot(u.1 - v.1);
            let (before, after) = (long(a, b), long(b, c));
            let r = radius.min(before / 2.0).min(after / 2.0);
            let toward = |to: (f32, f32), far: f32| (b.0 + (to.0 - b.0) / far.max(1e-3) * r, b.1 + (to.1 - b.1) / far.max(1e-3) * r);
            let right = (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0) > 0.0;
            (toward(a, before), toward(c, after), r, right)
        })
        .collect()
}

fn path(gfx: &Gfx, loops: &[Loop], radius: f32) -> Result<CompositionPath> {
    let v = |p: (f32, f32)| Vector2 { X: p.0, Y: p.1 };
    unsafe {
        let g = gfx.factory.CreatePathGeometry()?;
        let s = g.Open()?;
        s.SetFillMode(D2D1_FILL_MODE_WINDING);
        for l in loops.iter().filter(|l| l.len() > 2) {
            let c = corners(l, radius);
            s.BeginFigure(v(c[0].1), D2D1_FIGURE_BEGIN_FILLED);
            for (from, to, r, right) in c[1..].iter().chain(&c[..1]) {
                s.AddLine(v(*from));
                s.AddArc(&D2D1_ARC_SEGMENT {
                    point: v(*to),
                    size: D2D_SIZE_F { width: *r, height: *r },
                    rotationAngle: 0.0,
                    sweepDirection: if *right { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
            }
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        }
        s.Close()?;
        let source: IGeometrySource2D = Drawn(g.cast()?).into();
        CompositionPath::Create(&source)
    }
}

pub struct Sheet {
    pub root: ContainerVisual,
    /// Cut by the outline; starts at the window's corner.
    pub content: ContainerVisual,
    /// The wallpaper, as big as the monitor, which stays still while the window moves.
    still: Option<SpriteVisual>,
}

impl Sheet {
    /// Where the window's corner is on the monitor.
    pub fn at(&self, x: f32, y: f32) -> Result<()> {
        self.still.as_ref().map_or(Ok(()), |v| v.SetOffset(Vector3 { X: -x, Y: -y, Z: 0.0 }))
    }

    /// Everything in pixels of the window, `size` big. A wallpaper needs `at` to be in its place. `lines` are the marks between one block and the next.
    #[allow(clippy::too_many_arguments)]
    pub fn new(gfx: &Rc<Gfx>, s: &GlassStyle, p: &Palette, size: (f32, f32), blocks: &[Rect], loops: &[Loop], radius: f32, lines: &[Rect]) -> Result<Sheet> {
        let c = &gfx.compositor;
        let whole = Vector2 { X: size.0, Y: size.1 };
        let shape = path(gfx, loops, radius)?;
        let clip = || -> Result<CompositionGeometricClip> { c.CreateGeometricClipWithGeometry(&c.CreatePathGeometryWithPath(&shape)?) };
        let root = c.CreateContainerVisual()?;
        root.SetSize(whole)?;
        // Below the glass, which hides the part that falls inside.
        let reach = s.shadow_reach;
        for b in blocks {
            let v = c.CreateSpriteVisual()?;
            v.SetBrush(&s.shadow)?;
            v.SetOffset(Vector3 { X: b.x - reach, Y: b.y - reach + (reach * 0.18).round(), Z: 0.0 })?;
            v.SetSize(Vector2 { X: b.w + 2.0 * reach, Y: b.h + 2.0 * reach })?;
            root.Children()?.InsertAtTop(&v)?;
        }
        let body = c.CreateContainerVisual()?;
        body.SetSize(whole)?;
        body.SetClip(&clip()?)?;
        let bounds = blocks.iter().copied().reduce(|a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Rect { x, y, w: a.right().max(b.right()) - x, h: a.bottom().max(b.bottom()) - y }
        });
        let bounds = bounds.unwrap_or_default();
        let fill = |brush: &CompositionBrush, r: Rect| -> Result<()> {
            let v = c.CreateSpriteVisual()?;
            v.SetBrush(brush)?;
            v.SetOffset(Vector3 { X: r.x, Y: r.y, Z: 0.0 })?;
            v.SetSize(Vector2 { X: r.w, Y: r.h })?;
            body.Children()?.InsertAtTop(&v)
        };
        let mut still = None;
        match &s.backdrop {
            Backdrop::Live => {
                let src = CompositionEffectSourceParameter::Create(h!("behind"))?;
                let fx = Effect::saturation(src.cast::<IGraphicsEffectSource>()?, if p.dark { 1.55 } else { 1.35 });
                let brush = c.CreateEffectFactory(&fx)?.CreateBrush()?;
                brush.SetSourceParameter(h!("behind"), &c.CreateHostBackdropBrush()?)?;
                fill(&brush.cast()?, bounds)?;
            }
            Backdrop::Wallpaper(b) => {
                let v = c.CreateSpriteVisual()?;
                v.SetBrush(b)?;
                // Any monitor fits; the rest is cut away.
                v.SetSize(Vector2 { X: 16384.0, Y: 16384.0 })?;
                body.Children()?.InsertAtTop(&v)?;
                still = Some(v);
            }
            Backdrop::Solid => fill(&c.CreateColorBrushWithColor(ui_color(p.solid))?.cast()?, bounds)?,
        }
        let shade = |from, to| -> Result<CompositionBrush> {
            let b = c.CreateLinearGradientBrush()?;
            b.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
            b.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
            b.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(from))?)?;
            b.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(to))?)?;
            b.cast()
        };
        fill(&shade(p.tint.0, p.tint.1)?, bounds)?;
        for l in lines {
            fill(&c.CreateColorBrushWithColor(ui_color(p.line))?.cast()?, *l)?;
        }
        let content = c.CreateContainerVisual()?;
        content.SetSize(whole)?;
        body.Children()?.InsertAtTop(&content)?;
        // Twice as thick, because the outer half is cut away.
        let line = c.CreateSpriteShapeWithGeometry(&c.CreatePathGeometryWithPath(&shape)?)?;
        line.SetStrokeThickness(2.0)?;
        line.SetStrokeBrush(&shade(p.rim, if p.is_contrast { p.rim } else { p.rim.alpha(p.rim.a * 0.3) })?)?;
        let rim = c.CreateShapeVisual()?;
        rim.SetSize(whole)?;
        rim.Shapes()?.Append(&line)?;
        body.Children()?.InsertAtTop(&rim)?;
        root.Children()?.InsertAtTop(&body)?;
        Ok(Sheet { root, content, still })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_never_cross() {
        // An L: five corners to the right and one to the left.
        let l = [(0.0, 0.0), (100.0, 0.0), (100.0, 40.0), (30.0, 40.0), (30.0, 90.0), (0.0, 90.0)];
        let c = corners(&l, 22.0);
        assert_eq!(c.iter().filter(|c| c.3).count(), 5);
        assert!(!c[3].3);
        assert_eq!((c[0].0, c[0].1, c[0].2), ((0.0, 22.0), (22.0, 0.0), 22.0));
        // Half of the short side is the most each corner takes.
        assert_eq!((c[4].2, c[5].2), (15.0, 15.0));
    }
}
