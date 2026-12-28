//! Os espaços: guardar o que está aberto e remontar depois.
use crate::estado::{placa, Estado, LADO};
use doca_idioma::{t, tf};
use doca_tipos::{agrupar, App, Espaco, Imagem, ItemDock, Janela, JanelaSalva, LugarDaJanela, ModoDaJanela};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc::channel, Arc};
use std::time::{Duration, Instant};

const MAX_ESPACOS: usize = 20;
const MAX_JANELAS: usize = 40;
/// Quanto se espera a janela de um programa que foi aberto.
const ESPERA: Duration = Duration::from_secs(15);
/// Muitos programas põem a própria janela onde ela estava logo depois de mostrá-la: o lugar é conferido mais uma vez.
const ASSENTA: Duration = Duration::from_millis(1500);
/// Quem abre várias janelas de uma vez, como um navegador, ganha este tempo antes de ser chamado de novo.
const RESPIRO: Duration = Duration::from_secs(2);

/// O que está aberto agora, a da frente primeiro.
pub fn abertas(itens: &[ItemDock]) -> Vec<JanelaSalva> {
    let salva = |j: Janela| Some(JanelaSalva { app: itens.iter().find(|i| i.janelas.contains(&j))?.app.clone(), lugar: doca_janelas::lugar(j)? });
    doca_janelas::em_ordem().into_iter().filter_map(salva).take(MAX_JANELAS).collect()
}

impl Estado {
    /// Os do arquivo. Um ícone fixado cujo espaço não existe mais sai da dock.
    pub fn trazer_espacos(&mut self, mut espacos: Vec<Espaco>) {
        espacos.truncate(MAX_ESPACOS);
        espacos.iter_mut().for_each(|e| e.janelas.truncate(MAX_JANELAS));
        self.fixados.retain(|a| !a.espaco() || espacos.iter().any(|e| e.app().id == a.id));
        self.espacos = espacos;
    }
    pub fn espaco(&self, id: &str) -> Option<&Espaco> {
        self.espacos.iter().find(|e| e.app().id == id)
    }
    pub fn salvar_espaco(&mut self, janelas: Vec<JanelaSalva>) -> Result<(), String> {
        if self.espacos.len() >= MAX_ESPACOS {
            return Err(tf("Já há {} espaços. Apague um para salvar outro.", &[&MAX_ESPACOS]));
        }
        alguma(&janelas)?;
        let livre = |usado: &dyn Fn(u32) -> bool| (1..).find(|n| !usado(*n)).unwrap_or(0);
        let id = livre(&|n| self.espacos.iter().any(|e| e.id == n));
        let n = livre(&|n| self.espacos.iter().any(|e| e.nome == tf("Espaço {}", &[&n])));
        let e = Espaco { id, nome: tf("Espaço {}", &[&n]), janelas };
        self.fixados.push(e.app());
        self.espacos.push(e);
        Ok(())
    }
    pub fn atualizar_espaco(&mut self, id: &str, janelas: Vec<JanelaSalva>) -> Result<(), String> {
        alguma(&janelas)?;
        if let Some(e) = self.espacos.iter_mut().find(|e| e.app().id == id) {
            e.janelas = janelas;
        }
        Ok(())
    }
    pub fn renomear_espaco(&mut self, id: &str, nome: &str) {
        if let Some(e) = self.espacos.iter_mut().find(|e| e.app().id == id) {
            e.nome = nome.into();
        }
        if let Some(a) = self.fixados.iter_mut().find(|a| a.id == id) {
            a.nome = nome.into();
        }
    }
    pub fn apagar_espaco(&mut self, id: &str) {
        self.espacos.retain(|e| e.app().id != id);
        self.miniaturas.remove(id);
        self.desafixar(id);
    }
}

fn alguma(janelas: &[JanelaSalva]) -> Result<(), String> {
    if janelas.is_empty() {
        return Err(t("Não há nenhuma janela aberta para guardar.").into());
    }
    Ok(())
}

/// Enquanto existir, há uma remontagem em andamento.
pub struct Ocupado(pub Arc<AtomicBool>);
impl Drop for Ocupado {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

struct Programa<'a> {
    app: &'a App,
    /// Quando abri-lo, se até lá ainda faltar janela; `None` depois de aberto.
    abre: Option<Instant>,
    desiste: Instant,
    /// Quantas vezes ainda se pode abri-lo: um que fecha logo depois de abrir não prende a remontagem.
    vezes: usize,
    desistiu: bool,
}

/// Põe cada janela do espaço no lugar, abrindo o que não está aberto, e devolve os programas que faltaram.
/// Demora: chamar fora da thread da interface.
pub fn remontar(e: &Espaco, fixados: &[App], instalados: &[App], abrir: fn(&App) -> Result<(), String>) -> Vec<String> {
    let inicio = Instant::now();
    let mut programas: Vec<Programa> = vec![];
    for j in &e.janelas {
        if !programas.iter().any(|p| p.app.id == j.app.id) {
            programas.push(Programa { app: &j.app, abre: Some(inicio), desiste: inicio, vezes: vezes(&e.janelas, &j.app.id), desistiu: false });
        }
    }
    let mut postas: Vec<Option<Janela>> = vec![None; e.janelas.len()];
    let mut faltaram: Vec<String> = vec![];
    // As que foram abertas aqui e quando conferir o lugar delas.
    let mut novas: Vec<(usize, Option<Instant>)> = vec![];
    let (envia, erros) = channel::<String>();
    let mut primeira = true;
    loop {
        let vivas = doca_janelas::listar();
        let grupos = agrupar(fixados, instalados, &vivas);
        // Era a tela de abertura do programa: a de verdade ainda vem.
        novas.retain(|(i, _)| {
            let viva = postas[*i].is_some_and(|j| vivas.iter().any(|v| v.id == j));
            if !viva {
                postas[*i] = None;
            }
            viva
        });
        let falharam: Vec<String> = erros.try_iter().collect();
        for p in programas.iter_mut().filter(|p| !p.desistiu) {
            let faltam = |postas: &[Option<Janela>]| (0..postas.len()).filter(|i| postas[*i].is_none() && e.janelas[*i].app.id == p.app.id).collect::<Vec<_>>();
            let quer: Vec<_> = faltam(&postas).into_iter().map(|i| (i, &e.janelas[i].lugar)).collect();
            if quer.is_empty() {
                continue;
            }
            let livres: Vec<_> = do_programa(&grupos, p.app).into_iter().filter(|j| !postas.contains(&Some(*j))).filter_map(|j| Some((j, doca_janelas::lugar(j)?))).collect();
            let pares = casar(&quer, &livres);
            for &(i, j) in &pares {
                postas[i] = Some(j);
                if !doca_janelas::repor(j, &e.janelas[i].lugar) {
                    faltaram.push(p.app.nome.clone());
                } else if !primeira {
                    novas.push((i, Some(Instant::now() + ASSENTA)));
                }
            }
            let agora = Instant::now();
            if !pares.is_empty() && p.abre.is_none() {
                p.abre = Some(agora + RESPIRO);
            }
            if faltam(&postas).is_empty() {
                continue;
            }
            if p.vezes > 0 && p.abre.is_some_and(|t| agora >= t) {
                (p.abre, p.desiste, p.vezes) = (None, agora + ESPERA, p.vezes - 1);
                // Numa thread só dele: um pedido de administrador espera a pessoa responder.
                let (app, envia) = (p.app.clone(), envia.clone());
                std::thread::spawn(move || abrir(&app).map_err(|_| envia.send(app.id)));
            } else if (p.abre.is_none() || p.vezes == 0) && (agora >= p.desiste || falharam.contains(&p.app.id)) {
                p.desistiu = true;
                faltaram.push(p.app.nome.clone());
            }
        }
        if std::mem::take(&mut primeira) {
            doca_janelas::empilhar(&a_vista(e, &postas));
        }
        for (i, quando) in &mut novas {
            if quando.is_some_and(|t| Instant::now() >= t) {
                *quando = None;
                let salva = &e.janelas[*i];
                if postas[*i].is_some_and(|j| !doca_janelas::repor(j, &salva.lugar)) {
                    faltaram.push(salva.app.nome.clone());
                }
            }
        }
        let acabou = |p: &Programa| p.desistiu || (0..postas.len()).all(|i| postas[i].is_some() || e.janelas[i].app.id != p.app.id);
        if programas.iter().all(acabou) && novas.iter().all(|n| n.1.is_none()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    // Se a pessoa já foi para outra janela, a dela fica na frente.
    if !novas.is_empty() && doca_janelas::listar().iter().any(|j| j.ativa && postas.contains(&Some(j.id))) {
        doca_janelas::empilhar(&a_vista(e, &postas));
    }
    faltaram.sort();
    faltaram.dedup();
    faltaram
}

/// Cada abertura pode trazer uma janela só; mais duas para a que se perde no caminho.
fn vezes(janelas: &[JanelaSalva], id: &str) -> usize {
    janelas.iter().filter(|j| j.app.id == id).count() + 2
}

fn a_vista(e: &Espaco, postas: &[Option<Janela>]) -> Vec<Janela> {
    e.janelas.iter().zip(postas).filter(|(s, _)| s.lugar.modo != ModoDaJanela::Minimizada).filter_map(|(_, j)| *j).collect()
}

/// As janelas abertas do programa. O id muda se ele foi fixado ou instalado de outro jeito; o executável, não.
fn do_programa(grupos: &[ItemDock], app: &App) -> Vec<Janela> {
    let mesmo_exe = |g: &&ItemDock| matches!((&g.app.exe, &app.exe), (Some(a), Some(b)) if a.as_os_str().eq_ignore_ascii_case(b));
    grupos.iter().find(|g| g.app.id == app.id).or_else(|| grupos.iter().find(mesmo_exe)).map(|g| g.janelas.clone()).unwrap_or_default()
}

/// Junta cada lugar com uma janela, os pares mais próximos primeiro: a que já está no lugar fica nele.
fn casar(quer: &[(usize, &LugarDaJanela)], livres: &[(Janela, LugarDaJanela)]) -> Vec<(usize, Janela)> {
    let distancia = |a: &LugarDaJanela, b: &LugarDaJanela| {
        let longe = (a.x - b.x).abs() + (a.y - b.y).abs() + (a.largura - b.largura).abs() + (a.altura - b.altura).abs();
        longe + if a.monitor == b.monitor { 0.0 } else { 4.0 } + if a.modo == b.modo { 0.0 } else { 0.5 }
    };
    let mut pares: Vec<_> = quer.iter().flat_map(|(i, l)| livres.iter().map(move |(j, onde)| (distancia(l, onde), *i, *j))).collect();
    pares.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut v: Vec<(usize, Janela)> = vec![];
    for (_, i, j) in pares {
        if !v.iter().any(|p| p.0 == i || p.1 == j) {
            v.push((i, j));
        }
    }
    v
}

type Feitas = HashMap<String, (Vec<Option<Arc<Imagem>>>, Espaco, Arc<Imagem>)>;

/// O ícone do espaço; o mesmo de antes se nada mudou nele, para a dock não repintar.
pub fn desenho(e: &Espaco, icones: &HashMap<String, Option<Arc<Imagem>>>, feitas: &mut Feitas) -> Arc<Imagem> {
    let id = e.app().id;
    let partes: Vec<_> = e.janelas.iter().map(|j| icones.get(&j.app.id).cloned().flatten()).collect();
    let iguais = |a: &[Option<Arc<Imagem>>]| a.iter().map(|i| i.as_ref().map(Arc::as_ptr)).eq(partes.iter().map(|i| i.as_ref().map(Arc::as_ptr)));
    if let Some((_, _, feita)) = feitas.get(&id).filter(|(de, era, _)| era.janelas == e.janelas && iguais(de)) {
        return feita.clone();
    }
    let m = Arc::new(miniatura(&e.janelas, &partes));
    feitas.insert(id, (partes, e.clone(), m.clone()));
    m
}

/// O arranjo visto de longe sobre a placa dos grupos: cada janela com o ícone dela, os monitores lado a lado.
fn miniatura(janelas: &[JanelaSalva], icones: &[Option<Arc<Imagem>>]) -> Imagem {
    let mut bgra = placa();
    let mut por = |x: usize, y: usize, cor: [f32; 3], a: f32| {
        for (d, c) in bgra[(y * LADO + x) * 4..][..4].iter_mut().zip([cor[0], cor[1], cor[2], 255.0]) {
            *d = (c * a + f32::from(*d) * (1.0 - a)).min(255.0) as u8;
        }
    };
    let mut monitores: Vec<&str> = janelas.iter().map(|j| j.lugar.monitor.as_str()).collect();
    monitores.sort_unstable();
    monitores.dedup();
    let coluna = 100.0 / monitores.len().max(1) as f32;
    let todas = janelas.iter().all(|j| j.lugar.modo == ModoDaJanela::Minimizada);
    for (j, icone) in janelas.iter().zip(icones).rev().filter(|(j, _)| todas || j.lugar.modo != ModoDaJanela::Minimizada) {
        let l = &j.lugar;
        let (x, y, w, h) = if l.modo == ModoDaJanela::Maximizada { (0.0, 0.0, 1.0, 1.0) } else { (l.x, l.y, l.largura, l.altura) };
        let i = monitores.iter().position(|m| *m == l.monitor).unwrap_or(0);
        // Um vão entre as vizinhas, e nunca pequena demais para se ver.
        let medida = |v: f32, todo: f32| ((v.clamp(0.0, 1.0) * todo) as usize).max(16).min(todo as usize).saturating_sub(2);
        let (w, h) = (medida(w, coluna), medida(h, 68.0));
        let inicio = |v: f32, todo: f32, m: usize| ((v.clamp(0.0, 1.0) * todo) as usize).min((todo as usize).saturating_sub(m + 2)) + 1;
        let (x0, y0) = (14 + (coluna * i as f32) as usize + inicio(x, coluna, w), 30 + inicio(y, 68.0, h));
        for y in 0..h {
            for x in 0..w {
                let canto = |v: usize, m: usize| (5.0 - (v.min(m - 1 - v) as f32 + 0.5)).max(0.0);
                let d = canto(x, w).hypot(canto(y, h));
                let borda = x == 0 || y == 0 || x == w - 1 || y == h - 1 || d > 4.0;
                por(x0 + x, y0 + y, if borda { [120.0; 3] } else { [250.0; 3] }, (5.5 - d).clamp(0.0, 1.0) * 0.95);
            }
        }
        let Some(icone) = icone.as_ref().filter(|i| i.bgra.len() == LADO * LADO * 4) else { continue };
        let lado = w.min(h).saturating_sub(4).min(40);
        for y in 0..lado {
            for x in 0..lado {
                let faixa = |v: usize| v * LADO / lado..(v + 1) * LADO / lado;
                let n = (faixa(x).len() * faixa(y).len()) as f32;
                let media = |c: usize| faixa(y).flat_map(|py| faixa(x).map(move |px| (py * LADO + px) * 4 + c)).map(|p| f32::from(icone.bgra[p])).sum::<f32>() / n;
                let a = media(3) / 255.0;
                if a > 0.0 {
                    // O ícone vem pré-multiplicado.
                    por(x0 + (w - lado) / 2 + x, y0 + (h - lado) / 2 + y, [0, 1, 2].map(|c| media(c) / a), a);
                }
            }
        }
    }
    Imagem { largura: LADO as u32, altura: LADO as u32, bgra }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn app(id: &str) -> App {
        App { id: id.into(), nome: id.into(), exe: None }
    }
    fn em(x: f32, monitor: &str) -> LugarDaJanela {
        LugarDaJanela { monitor: monitor.into(), x, y: 0.0, largura: 0.5, altura: 1.0, modo: ModoDaJanela::Normal }
    }
    fn salva(id: &str, x: f32) -> JanelaSalva {
        JanelaSalva { app: app(id), lugar: em(x, "m") }
    }

    #[test]
    fn nome_livre_limites_e_o_icone_na_dock() {
        let mut e = Estado::default();
        assert!(e.salvar_espaco(vec![]).is_err() && e.fixados.is_empty());
        for _ in 0..3 {
            e.salvar_espaco(vec![salva("a", 0.0)]).unwrap();
        }
        let (um, dois) = (e.fixados[0].id.clone(), e.fixados[1].id.clone());
        e.apagar_espaco(&dois);
        e.renomear_espaco(&um, "Trabalho");
        assert_eq!(e.fixados.iter().map(|a| a.nome.as_str()).collect::<Vec<_>>(), ["Trabalho", "Espaço 3"]);
        e.salvar_espaco(vec![salva("a", 0.0)]).unwrap();
        assert_eq!((e.espacos[2].nome.as_str(), e.espacos[2].id), ("Espaço 1", 2));
        // Fora da dock ele continua existindo, e pode voltar.
        e.desafixar(&um);
        e.fixar(&um);
        assert_eq!(e.fixados.last().unwrap().nome, "Trabalho");
        assert!(e.atualizar_espaco(&um, vec![]).is_err() && e.espaco(&um).unwrap().janelas.len() == 1);
        while e.salvar_espaco(vec![salva("a", 0.0)]).is_ok() {}
        assert_eq!(e.espacos.len(), MAX_ESPACOS);
        assert!(!e.faltam_icones().iter().any(App::espaco));
    }

    #[test]
    fn do_arquivo_so_o_que_cabe_e_existe() {
        let espaco = |id| Espaco { id, nome: "x".into(), janelas: vec![salva("a", 0.0); 60] };
        let mut e = Estado::default();
        e.fixados = vec![app("a"), espaco(1).app(), espaco(99).app()];
        e.trazer_espacos((1..=30).map(espaco).collect());
        assert_eq!((e.espacos.len(), e.espacos[0].janelas.len()), (MAX_ESPACOS, MAX_JANELAS));
        assert_eq!(e.fixados, [app("a"), espaco(1).app()]);
    }

    #[test]
    fn cada_lugar_fica_com_a_janela_mais_perto() {
        let (a, b, c) = (em(0.0, "m"), em(0.5, "m"), em(0.5, "outro"));
        assert_eq!(casar(&[(0, &a), (1, &b)], &[(7, em(0.5, "m")), (8, em(0.1, "m"))]), [(1, 7), (0, 8)]);
        assert_eq!(casar(&[(0, &b), (1, &c)], &[(7, c.clone())]), [(1, 7)], "falta uma");
        assert_eq!(casar(&[(4, &a)], &[(7, c.clone()), (8, b.clone())]), [(4, 8)], "sobra uma");
    }

    #[test]
    fn o_programa_pelo_id_e_senao_pelo_executavel() {
        let item = |id: &str, exe: &str, j| ItemDock { app: App { exe: Some(exe.into()), ..app(id) }, fixado: false, janelas: vec![j], ativo: false, icone: None, marca: Default::default() };
        let g = [item("site", r"C:\n.exe", 1), item("navegador", r"C:\n.exe", 2)];
        assert_eq!(do_programa(&g, &g[1].app), [2]);
        assert_eq!(do_programa(&g, &App { exe: Some(r"c:\N.EXE".into()), ..app("antigo") }), [1]);
        assert!(do_programa(&g, &app("nada")).is_empty());
    }

    #[test]
    fn a_miniatura_mostra_o_arranjo_e_nao_se_refaz_a_toa() {
        let verde = Arc::new(Imagem { largura: 128, altura: 128, bgra: [0, 255, 0, 255].repeat(128 * 128) });
        let icones = HashMap::from([("a".to_string(), Some(verde))]);
        let mut e = Espaco { id: 1, nome: "x".into(), janelas: vec![salva("a", 0.0), salva("b", 0.5)] };
        let mut feitas = Feitas::new();
        let m = desenho(&e, &icones, &mut feitas);
        let em = |x: usize, y: usize| &m.bgra[(y * LADO + x) * 4..][..3];
        assert_eq!((em(39, 64), em(64, 20)[0] < 100), (&[0, 255, 0][..], true));
        assert!(em(89, 64).iter().all(|c| *c > 230));
        assert!(Arc::ptr_eq(&m, &desenho(&e, &icones, &mut feitas)));
        e.janelas[0].lugar.modo = ModoDaJanela::Minimizada;
        assert!(!Arc::ptr_eq(&m, &desenho(&e, &icones, &mut feitas)));
        // Lugares absurdos, de um arquivo mexido à mão, não saem do desenho.
        let ruim = |x, largura| JanelaSalva { app: app("a"), lugar: LugarDaJanela { x, y: x, largura, altura: largura, ..super::testes::em(0.0, &x.to_string()) } };
        miniatura(&(0..MAX_JANELAS).map(|i| ruim(i as f32 - 9.0, i as f32 - 20.0)).collect::<Vec<_>>(), &vec![icones["a"].clone(); MAX_JANELAS]);
    }
}
