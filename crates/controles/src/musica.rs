use crate::sinal::{resultado, Sinal, FIM, MIDIA, NIVEL, SESSAO, TEMPO};
use doca_tipos::{Controle, Imagem, Musica};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Sessao, GlobalSystemMediaTransportControlsSessionManager as Gerente, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Situacao,
};
use windows::Storage::Streams::{Buffer, DataReader, IRandomAccessStreamReference, InputStreamOptions};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapInterpolationModeFant, WICConvertBitmapSource, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows_core::Result;

const LADO_DA_CAPA: u32 = 256;
const SEGUNDO: f64 = 1e7;

pub fn ler() -> Option<Musica> {
    let sinal = Arc::default();
    let sessao = gerente(&sinal)?.GetCurrentSession().ok()?;
    let ficha = ficha(&sinal, &sessao)?;
    tocando(&sessao, ficha).ok()
}

/// Falha se não há música ou se quem toca não aceita o pedido; nada a fazer nos dois casos.
pub fn agir(c: &Controle) -> Option<()> {
    let sinal = Arc::default();
    let s = gerente(&sinal)?.GetCurrentSession().ok()?;
    let pedido = match c {
        Controle::TocarPausar => s.TryTogglePlayPauseAsync(),
        Controle::Anterior => s.TrySkipPreviousAsync(),
        Controle::Proxima => s.TrySkipNextAsync(),
        Controle::IrPara(segundos) if segundos.is_finite() => {
            let t = s.GetTimelineProperties().ok()?;
            let (inicio, min, max) = (t.StartTime().ok()?.Duration, t.MinSeekTime().ok()?.Duration, t.MaxSeekTime().ok()?.Duration);
            s.TryChangePlaybackPositionAsync(destino(*segundos, inicio, min, max))
        }
        _ => return None,
    }
    .ok()?;
    resultado!(&sinal, pedido).map(drop)
}

fn destino(segundos: f32, inicio: i64, min: i64, max: i64) -> i64 {
    let alvo = inicio.saturating_add((f64::from(segundos.max(0.0)) * SEGUNDO) as i64);
    // Quem não diz até onde dá para ir manda zero nos dois.
    if max > min {
        alvo.clamp(min, max)
    } else {
        alvo
    }
}

/// Chama `ao_ler` no começo e a cada evento, mude ou não a música. Sem `posicao`, os eventos dela nem são pedidos.
pub fn vigiar(sinal: &Arc<Sinal>, posicao: bool, mut ao_ler: impl FnMut(Option<Musica>)) {
    let gerente = loop {
        if let Some(g) = Ouvinte::do_gerente(sinal) {
            break g;
        }
        if sinal.acabou() {
            return;
        }
        ao_ler(None);
        if sinal.esperar(Some(Duration::from_secs(30))) & FIM != 0 {
            return;
        }
    };
    let (mut atual, mut da_vez) = (None, None);
    let mut bits = SESSAO;
    while bits & FIM == 0 {
        if bits & SESSAO != 0 {
            atual = gerente.0.GetCurrentSession().ok().map(|s| Ouvinte::da_sessao(sinal, s, posicao));
        }
        if bits & (SESSAO | MIDIA) != 0 {
            da_vez = atual.as_ref().and_then(|s| ficha(sinal, &s.0));
        }
        // Solto no meio da leitura, ela vem vazia sem a música ter parado.
        if sinal.acabou() {
            return;
        }
        ao_ler(atual.as_ref().zip(da_vez.clone()).and_then(|(s, f)| tocando(&s.0, f).ok()));
        bits = sinal.esperar(None);
    }
}

/// Os registros nos eventos do gerente ou de uma sessão, desfeitos ao soltar.
struct Ouvinte<T>(T, Vec<Desfazer<T>>);
type Desfazer<T> = (fn(&T, i64) -> Result<()>, i64);

impl<T> Drop for Ouvinte<T> {
    fn drop(&mut self) {
        for (tirar, registro) in &self.1 {
            let _ = tirar(&self.0, *registro);
        }
    }
}

impl Ouvinte<Gerente> {
    fn do_gerente(sinal: &Arc<Sinal>) -> Option<Self> {
        let g = gerente(sinal)?;
        let r = g.CurrentSessionChanged(&ao_mudar(sinal, SESSAO)).ok()?;
        Some(Self(g, vec![(Gerente::RemoveCurrentSessionChanged, r)]))
    }
}

impl Ouvinte<Sessao> {
    fn da_sessao(sinal: &Arc<Sinal>, s: Sessao, posicao: bool) -> Self {
        let mut registros: Vec<(Result<i64>, fn(&Sessao, i64) -> Result<()>)> =
            vec![(s.MediaPropertiesChanged(&ao_mudar(sinal, MIDIA)), Sessao::RemoveMediaPropertiesChanged), (s.PlaybackInfoChanged(&ao_mudar(sinal, NIVEL)), Sessao::RemovePlaybackInfoChanged)];
        if posicao {
            registros.push((s.TimelinePropertiesChanged(&ao_mudar(sinal, TEMPO)), Sessao::RemoveTimelinePropertiesChanged));
        }
        let registros = registros.into_iter().filter_map(|(r, tirar)| Some((tirar, r.ok()?))).collect();
        Self(s, registros)
    }
}

fn ao_mudar<A, B>(sinal: &Arc<Sinal>, bit: u32) -> TypedEventHandler<A, B>
where
    A: windows_core::RuntimeType + 'static,
    B: windows_core::RuntimeType + 'static,
{
    let sinal = sinal.clone();
    TypedEventHandler::new(move |_, _| {
        sinal.avisar(bit);
        Ok(())
    })
}

fn gerente(sinal: &Arc<Sinal>) -> Option<Gerente> {
    let pedido = Gerente::RequestAsync().ok()?;
    resultado!(sinal, pedido)
}

/// Título, artista e capa. `None` se o programa não diz o que toca.
type Ficha = (String, String, Option<Arc<Imagem>>);

fn ficha(sinal: &Arc<Sinal>, s: &Sessao) -> Option<Ficha> {
    let pedido = s.TryGetMediaPropertiesAsync().ok()?;
    let m = resultado!(sinal, pedido)?;
    let titulo = m.Title().unwrap_or_default().to_string();
    let artista = m.Artist().unwrap_or_default().to_string();
    if titulo.is_empty() && artista.is_empty() {
        return None;
    }
    let capa = m.Thumbnail().ok().and_then(|c| baixar(sinal, &c)).and_then(|b| reduzir(&b).ok());
    Some((titulo, artista, capa.map(Arc::new)))
}

/// Tudo para a memória antes de decodificar: se o outro programa travar, dá para desistir.
fn baixar(sinal: &Arc<Sinal>, capa: &IRandomAccessStreamReference) -> Option<Vec<u8>> {
    const MAXIMO: u64 = 32 << 20;
    let abrir = capa.OpenReadAsync().ok()?;
    let fluxo = resultado!(sinal, abrir)?;
    let tamanho = fluxo.Size().ok().filter(|t| (1..=MAXIMO).contains(t))? as u32;
    let ler = fluxo.ReadAsync(&Buffer::Create(tamanho).ok()?, tamanho, InputStreamOptions::None).ok()?;
    let lido = resultado!(sinal, ler)?;
    let mut bytes = vec![0; lido.Length().ok()? as usize];
    DataReader::FromBuffer(&lido).ok()?.ReadBytes(&mut bytes).ok()?;
    Some(bytes)
}

fn reduzir(bytes: &[u8]) -> Result<Imagem> {
    unsafe {
        let fabrica: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let fluxo = fabrica.CreateStream()?;
        fluxo.InitializeFromMemory(bytes)?;
        let quadro = fabrica.CreateDecoderFromStream(&fluxo, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        // Converte antes de reduzir: a média só sai certa com o alfa já multiplicado.
        let mut imagem: IWICBitmapSource = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &quadro)?;
        let (mut l, mut a) = (0, 0);
        imagem.GetSize(&mut l, &mut a)?;
        if u64::from(l) * u64::from(a) > 40_000_000 {
            return Err(windows::Win32::Foundation::E_BOUNDS.into());
        }
        let (largura, altura) = caber(l, a, LADO_DA_CAPA);
        if (largura, altura) != (l, a) {
            let menor = fabrica.CreateBitmapScaler()?;
            menor.Initialize(&imagem, largura, altura, WICBitmapInterpolationModeFant)?;
            imagem = menor.into();
        }
        let mut bgra = vec![0; largura as usize * altura as usize * 4];
        imagem.CopyPixels(std::ptr::null(), largura * 4, &mut bgra)?;
        Ok(Imagem { largura, altura, bgra })
    }
}

/// O tamanho com o lado maior em até `lado`, na mesma proporção.
fn caber(l: u32, a: u32, lado: u32) -> (u32, u32) {
    let maior = l.max(a);
    if maior <= lado {
        return (l, a);
    }
    let menor = |v: u32| ((u64::from(v) * u64::from(lado) / u64::from(maior)) as u32).max(1);
    (menor(l), menor(a))
}

fn tocando(s: &Sessao, (titulo, artista, capa): Ficha) -> Result<Musica> {
    let info = s.GetPlaybackInfo()?;
    let pode = info.Controls()?;
    let tocando = info.PlaybackStatus()? == Situacao::Playing;
    let velocidade = info.PlaybackRate().and_then(|v| v.Value()).unwrap_or(1.0);
    let t = s.GetTimelineProperties()?;
    let inicio = t.StartTime()?.Duration;
    let agora = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64();
    let (posicao, duracao) = tempo(t.Position()?.Duration - inicio, t.EndTime()?.Duration - inicio, t.LastUpdatedTime()?.UniversalTime, agora, if tocando { velocidade } else { 0.0 });
    Ok(Musica { titulo, artista, capa, tocando, posicao, duracao, pode_voltar: pode.IsPreviousEnabled()?, pode_avancar: pode.IsNextEnabled()? })
}

/// Posição e duração em segundos. O Windows guarda a posição de quando o programa falou, e não a de agora.
fn tempo(posicao: i64, duracao: i64, medida: i64, agora_unix: f64, velocidade: f64) -> (f32, f32) {
    const DE_1601_A_1970: f64 = 11_644_473_600.0;
    let duracao = (duracao as f64 / SEGUNDO).max(0.0);
    // Sem hora da medida, ou com o relógio acertado no meio, vale a posição crua.
    let passou = if medida > 0 { (agora_unix + DE_1601_A_1970 - medida as f64 / SEGUNDO).max(0.0) } else { 0.0 };
    let posicao = (posicao as f64 / SEGUNDO + passou * velocidade).max(0.0);
    // Sem duração (rádio, transmissão ao vivo) não há onde parar.
    (if duracao > 0.0 { posicao.min(duracao) } else { posicao } as f32, duracao as f32)
}

/// Onde a música está `passou` segundos depois de medida: a mesma conta de quem mostra.
pub fn adiantada(m: &Musica, passou: f32) -> f32 {
    let posicao = if m.tocando { m.posicao + passou } else { m.posicao };
    if m.duracao > 0.0 {
        posicao.min(m.duracao)
    } else {
        posicao
    }
}

/// A posição só conta quando foge da que quem mostra já calcula sozinho.
pub fn mudou(antes: Option<&Musica>, agora: Option<&Musica>, passou: f32) -> bool {
    const FOLGA: f32 = 1.0;
    match (antes, agora) {
        (Some(a), Some(b)) => (adiantada(a, passou) - b.posicao).abs() > FOLGA || *a != Musica { posicao: a.posicao, ..b.clone() },
        _ => antes.is_some() != agora.is_some(),
    }
}

/// Deixa passar a primeira leitura e as que mudam a música, a capa ou se está tocando.
pub fn so_ao_mudar(aviso: impl Fn(Option<Musica>)) -> impl FnMut(Option<Musica>) {
    let mut antes: Option<Option<Musica>> = None;
    move |agora| {
        let igual = match (&antes, &agora) {
            (Some(Some(a)), Some(b)) => (&a.titulo, &a.artista, &a.capa, a.tocando) == (&b.titulo, &b.artista, &b.capa, b.tocando),
            (Some(a), b) => a.is_none() && b.is_none(),
            (None, _) => false,
        };
        if !igual {
            antes = Some(agora.clone());
            aviso(agora);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn musica(posicao: f32, tocando: bool) -> Musica {
        Musica { titulo: "a".into(), artista: "b".into(), capa: None, tocando, posicao, duracao: 100., pode_voltar: true, pode_avancar: true }
    }

    #[test]
    fn segundo_a_segundo_nao_avisa_e_pulo_avisa() {
        let a = musica(10., true);
        assert!(!mudou(Some(&a), Some(&musica(15.3, true)), 5.));
        assert!(mudou(Some(&a), Some(&musica(40., true)), 5.));
        assert!(mudou(Some(&a), Some(&musica(10., true)), 5.));
        assert!(mudou(Some(&a), Some(&musica(15., false)), 5.));
        assert!(!mudou(Some(&musica(10., false)), Some(&musica(10., false)), 500.));
        assert!(mudou(None, Some(&a), 0.) && mudou(Some(&a), None, 0.) && !mudou(None, None, 9.));
        assert_eq!(adiantada(&musica(99., true), 30.), 100.);
    }

    #[test]
    fn avisa_a_primeira_e_so_o_que_importa() {
        let vistas = std::cell::RefCell::new(Vec::new());
        let mut ler = so_ao_mudar(|m| vistas.borrow_mut().push(m));
        let capa = |cor| Some(Arc::new(Imagem { largura: 1, altura: 1, bgra: vec![cor; 4] }));
        let a = musica(10., true);
        let com_capa = Musica { capa: capa(1), ..a.clone() };
        let outra_capa = Musica { capa: capa(2), ..a.clone() };
        let pausada = Musica { tocando: false, ..outra_capa.clone() };
        let outra = Musica { titulo: "c".into(), ..pausada.clone() };
        ler(None);
        ler(None);
        ler(Some(a.clone()));
        ler(Some(musica(90., true)));
        ler(Some(Musica { duracao: 5., pode_voltar: false, ..a.clone() }));
        ler(Some(com_capa.clone()));
        ler(Some(Musica { capa: capa(1), ..a.clone() }));
        for m in [&outra_capa, &pausada, &outra] {
            ler(Some(m.clone()));
        }
        ler(None);
        drop(ler);
        assert_eq!(vistas.into_inner(), [None, Some(a), Some(com_capa), Some(outra_capa), Some(pausada), Some(outra), None]);
    }

    #[test]
    fn posicao_de_agora() {
        let (s, unix) = (10_000_000, 11_644_473_600i64);
        assert_eq!(tempo(10 * s, 100 * s, (unix + 50) * s, 55., 1.), (15., 100.));
        assert_eq!(tempo(10 * s, 100 * s, (unix + 50) * s, 55., 0.), (10., 100.));
        assert_eq!(tempo(10 * s, 100 * s, (unix + 50) * s, 55., 2.), (20., 100.));
        assert_eq!(tempo(10 * s, 100 * s, (unix + 50) * s, 900., 1.), (100., 100.));
        assert_eq!(tempo(10 * s, 100 * s, 0, 55., 1.), (10., 100.));
        assert_eq!(tempo(10 * s, 0, (unix + 50) * s, 55., 1.), (15., 0.));
        assert_eq!(tempo(-5, -5, (unix + 90) * s, 55., 1.), (0., 0.));
    }

    #[test]
    fn destino_dentro_do_que_da() {
        let s = 10_000_000;
        assert_eq!(destino(30., 0, 0, 100 * s), 30 * s);
        assert_eq!(destino(300., 0, 0, 100 * s), 100 * s);
        assert_eq!(destino(-3., 5 * s, 5 * s, 100 * s), 5 * s);
        assert_eq!(destino(30., 0, 0, 0), 30 * s);
    }

    #[test]
    fn capa_cabe_sem_deformar() {
        assert_eq!(caber(1000, 500, 256), (256, 128));
        assert_eq!(caber(100, 60, 256), (100, 60));
        assert_eq!(caber(100_000, 1, 256), (256, 1));
    }

    #[test]
    fn capa_decodificada_e_lixo_recusado() {
        crate::com();
        let mut bmp = b"BM".to_vec();
        let (l, a) = (600i32, 300i32);
        for v in [54 + l * a * 4, 0, 54, 40, l, a, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
            bmp.extend(v.to_le_bytes());
        }
        bmp.extend([10, 20, 30, 255].repeat((l * a) as usize));
        let i = reduzir(&bmp).unwrap();
        assert_eq!((i.largura, i.altura, i.bgra.len(), &i.bgra[..4]), (256, 128, 256 * 128 * 4, &[10, 20, 30, 255][..]));
        assert!(reduzir(b"nada").is_err());
    }
}
