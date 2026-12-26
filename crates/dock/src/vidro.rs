//! Uma placa de vidro cujas bordas são fórmulas. O `Glass` do compose só aceita números, e a ilha dos
//! ícones precisa que a borda saia da mesma conta que move os ícones, no mesmo quadro.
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

pub struct Vidro {
    pub raiz: ContainerVisual,
    /// Com origem no canto da placa; não é cortado por ela.
    pub conteudo: ContainerVisual,
    /// No mesmo lugar, mas só aparece o que está dentro da placa.
    pub janela: ContainerVisual,
    /// Os números dela: x, y, w, h, r e c, que as fórmulas chamam de `g`.
    pub props: CompositionPropertySet,
    tinta: SpriteVisual,
    placa: [Visual; 3],
}

fn degrade(c: &Compositor, cores: [Color; 2]) -> Result<CompositionLinearGradientBrush> {
    let b = c.CreateLinearGradientBrush()?;
    b.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
    b.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
    for (i, cor) in cores.into_iter().enumerate() {
        b.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(i as f32, ui_color(cor))?)?;
    }
    Ok(b)
}

impl Vidro {
    /// O lugar da placa são fórmulas sobre `g` (os números da placa) e `l` (a lente). `area` é a da dock e `tela`, a
    /// altura do monitor; `dx` diz quanto quem contém a placa está para o lado, e `topo`, para baixo.
    #[allow(clippy::too_many_arguments)]
    pub fn novo(gfx: &Rc<Gfx>, area: (f32, f32), tela: f32, dx: &str, topo: &str, [x, y, w, h]: [&str; 4], lente: &CompositionPropertySet, estilo: &GlassStyle, p: &Palette) -> Result<Vidro> {
        let c = &gfx.compositor;
        let props = c.CreatePropertySet()?;
        for n in [h!("x"), h!("y"), h!("w"), h!("h"), h!("r"), h!("c"), h!("o"), h!("f"), h!("i"), h!("m"), h!("n"), h!("e"), h!("d"), h!("p")] {
            props.InsertScalar(n, 0.0)?;
        }
        let liga = |o: &CompositionObject, nome: &HSTRING, f: String| -> Result<()> {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(f))?;
            e.SetReferenceParameter(h!("g"), &props)?;
            e.SetReferenceParameter(h!("l"), lente)?;
            o.StartAnimation(nome, &e)
        };
        let tudo = Vector2 { X: area.0, Y: area.1 };
        // Meio pixel para dentro deixa o traço de 1 px inteiro em cima de uma linha.
        let contorno = |dentro: f32| -> Result<CompositionRoundedRectangleGeometry> {
            let g = c.CreateRoundedRectangleGeometry()?;
            let o: CompositionObject = g.cast()?;
            liga(&o, h!("Offset"), format!("Vector2({x} + {dentro}, {y} + {dentro})"))?;
            liga(&o, h!("Size"), format!("Vector2(Max({w} - 2 * {dentro}, 0), Max({h} - 2 * {dentro}, 0))"))?;
            liga(&o, h!("CornerRadius"), format!("Vector2(g.r - {dentro}, g.r - {dentro})"))?;
            Ok(g)
        };

        let raiz = c.CreateContainerVisual()?;
        let sombra = c.CreateSpriteVisual()?;
        let r = estilo.shadow_reach;
        sombra.SetBrush(&estilo.shadow)?;
        liga(&sombra.cast()?, h!("Offset"), format!("Vector3({x} - {r}, {y} - {r} + {}, 0)", (r * 0.18).round()))?;
        liga(&sombra.cast()?, h!("Size"), format!("Vector2({w} + {}, {h} + {})", r * 2.0, r * 2.0))?;

        let corpo = c.CreateContainerVisual()?;
        corpo.SetSize(tudo)?;
        corpo.SetClip(&c.CreateGeometricClipWithGeometry(&contorno(0.0)?)?)?;
        let atras: CompositionBrush = match &estilo.backdrop {
            Backdrop::Live => {
                let fonte = CompositionEffectSourceParameter::Create(h!("atras"))?;
                let efeito = Effect::saturation(fonte.cast::<IGraphicsEffectSource>()?, if p.dark { 1.55 } else { 1.35 });
                let b = c.CreateEffectFactory(&efeito)?.CreateBrush()?;
                b.SetSourceParameter(h!("atras"), &c.CreateHostBackdropBrush()?)?;
                b.cast()?
            }
            Backdrop::Wallpaper(b) => b.clone(),
            Backdrop::Solid => c.CreateColorBrushWithColor(ui_color(p.solid))?.cast()?,
        };
        // O papel de parede não anda com a placa: ela é que passa por cima dele.
        let parado = matches!(estilo.backdrop, Backdrop::Wallpaper(_));
        let mut tinta = None;
        for (i, (b, parado)) in [(atras, parado), (degrade(c, [p.tint.0, p.tint.1])?.cast()?, false)].into_iter().enumerate() {
            let v = c.CreateSpriteVisual()?;
            v.SetBrush(&b)?;
            corpo.Children()?.InsertAtTop(&v)?;
            if i == 1 {
                tinta = Some(v.clone());
            }
            if parado {
                v.SetSize(Vector2 { X: area.0, Y: tela })?;
                liga(&v.cast()?, h!("Offset"), format!("Vector3(-{dx}, -{topo}, 0)"))?;
                continue;
            }
            liga(&v.cast()?, h!("Offset"), format!("Vector3({x}, {y}, 0)"))?;
            liga(&v.cast()?, h!("Size"), format!("Vector2({w}, {h})"))?;
        }
        let tinta = tinta.expect("camada de tinta criada");

        let borda = c.CreateShapeVisual()?;
        borda.SetSize(tudo)?;
        let traco = c.CreateSpriteShapeWithGeometry(&contorno(0.5)?)?;
        traco.SetStrokeThickness(1.0)?;
        let luz = if p.dark { 0.30 } else { 0.95 };
        traco.SetStrokeBrush(&degrade(c, [p.rim.alpha(luz), p.rim.alpha(luz * 0.35)])?)?;
        borda.Shapes()?.Append(&traco)?;

        let conteudo = c.CreateContainerVisual()?;
        liga(&conteudo.cast()?, h!("Offset"), format!("Vector3({x}, {y}, 0)"))?;
        let janela = c.CreateContainerVisual()?;
        liga(&janela.cast()?, h!("Size"), format!("Vector2({w}, {h})"))?;
        janela.SetClip(&c.CreateInsetClip()?)?;
        conteudo.Children()?.InsertAtTop(&janela)?;
        let filhos = raiz.Children()?;
        let placa = [sombra.cast::<Visual>()?, corpo.cast()?, borda.cast()?];
        for v in placa.iter().chain([&conteudo.cast()?]) {
            filhos.InsertAtTop(v)?;
        }
        Ok(Vidro { raiz, conteudo, janela, props, tinta, placa })
    }

    /// Quanto do vidro se vê; o conteúdo fica.
    pub fn some(&self, opacidade: f32, tempo: Duration) -> Result<()> {
        self.placa.iter().try_for_each(|v| fade(v, None, opacidade, tempo, Duration::ZERO))
    }

    pub fn tingir(&self, c: &Compositor, p: &Palette) -> Result<()> {
        self.tinta.SetBrush(&degrade(c, [p.tint.0, p.tint.1])?)
    }
}
