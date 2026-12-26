//! A barra de tarefas do Windows: esconder, e sempre conseguir devolver.
mod guarda;
mod sistema;
mod vigia;

use doca_tipos::{Janela, Lado};
use sistema::{Trava, Windows};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use windows::Win32::UI::Shell::{ABS_ALWAYSONTOP, ABS_AUTOHIDE};

/// O que `esconder` e `restaurar` pedem ao Windows; nos testes, um sistema falso.
trait Sistema {
    /// A barra principal e as dos outros monitores. Vazio se o Explorer não está rodando.
    fn barras(&self) -> Vec<Janela>;
    /// Os bits `ABS_*`, ou `None` se o Explorer não responde.
    fn estado(&self) -> Option<u32>;
    fn definir_estado(&self, estado: u32);
    /// Só pede, sem esperar o Explorer. Falso se o pedido nem foi aceito.
    fn mostrar(&self, barra: Janela, sim: bool) -> bool;
    fn visivel(&self, barra: Janela) -> bool;
    fn esperar(&self);
}

/// Barra visível e sem auto-ocultar, para quando a anotação não diz nada que preste.
const PADRAO: u32 = 0;

/// Anota o estado atual em disco e só então esconde a barra em todos os monitores.
/// Com erro, a barra ficou como estava ou foi devolvida.
pub fn esconder() -> Result<(), String> {
    let arquivo = arquivo().ok_or("sem LOCALAPPDATA para anotar o estado da barra")?;
    let _trava = Trava::pegar().ok_or("a barra está sendo mexida por outro processo da Doca")?;
    esconder_com(&Windows, &arquivo)
}

/// Devolve o que a anotação diz e a apaga. Sem anotação, não faz nada. Pode ser chamada de novo.
pub fn restaurar() {
    let Some(arquivo) = arquivo() else { return };
    if !pendente_em(&arquivo) {
        return;
    }
    let Some(_trava) = Trava::pegar() else { return };
    // Falhou: a anotação continua lá, `pendente` diz isso e o guarda ou a próxima execução tentam de novo.
    let _ = restaurar_com(&Windows, &arquivo);
}

/// Existe uma anotação: a barra é nossa para devolver.
pub fn pendente() -> bool {
    arquivo().is_some_and(|a| pendente_em(&a))
}

/// Inicia o processo guarda (`exe --guarda <pid>`), fora da árvore deste processo.
pub fn iniciar_guarda() -> Result<(), String> {
    guarda::iniciar()
}

/// O que o processo guarda faz: espera `pid` acabar e devolve a barra.
pub fn guardar(pid: u32) {
    guarda::esperar_e_devolver(pid, guarda::criacao_nos_argumentos(std::env::args()), || {
        restaurar();
        !pendente()
    });
}

/// Reserva `grossura` pixels físicos nesse lado do monitor da janela, para as janelas maximizadas.
pub fn reservar(janela: Janela, lado: Lado, grossura: i32) {
    sistema::reservar(janela, lado, grossura);
}

pub use vigia::{vigiar, Vigia};

pub fn liberar(janela: Janela) {
    sistema::liberar(janela);
}

fn arquivo() -> Option<PathBuf> {
    let pasta = std::env::var_os("LOCALAPPDATA").filter(|p| !p.is_empty())?;
    Some(Path::new(&pasta).join("Doca").join("barra.json"))
}

fn pendente_em(arquivo: &Path) -> bool {
    arquivo.try_exists().unwrap_or(true)
}

fn esconder_com(s: &impl Sistema, arquivo: &Path) -> Result<(), String> {
    let anotado = ler(arquivo)?;
    // Logo depois de o Explorer reiniciar, a barra pode levar um instante para responder.
    let estado = (0..5)
        .find_map(|_| {
            s.estado().or_else(|| {
                s.esperar();
                None
            })
        })
        .ok_or("o Explorer não está respondendo")?;
    if anotado.is_none() {
        anotar(arquivo, estado).map_err(|e| format!("não deu para anotar o estado da barra: {e}"))?;
    }
    s.definir_estado(estado | ABS_AUTOHIDE);
    let barras = s.barras();
    if barras.is_empty() || !barras.iter().all(|&b| s.mostrar(b, false)) {
        let volta = restaurar_com(s, arquivo).err().map(|e| format!("; {e}")).unwrap_or_default();
        return Err(format!("o Windows não deixou esconder a barra{volta}"));
    }
    Ok(())
}

fn restaurar_com(s: &impl Sistema, arquivo: &Path) -> Result<(), String> {
    let lido = ler(arquivo);
    if lido == Ok(None) {
        return Ok(());
    }
    let alvo = lido.as_ref().ok().copied().flatten().unwrap_or(PADRAO);
    for _ in 0..20 {
        // Pede sempre, mesmo que já pareça visível: um "esconder" assíncrono pode ainda estar na fila.
        let barras = s.barras();
        for &b in &barras {
            s.mostrar(b, true);
        }
        if s.estado().is_some() {
            s.definir_estado(alvo);
        }
        s.esperar();
        // As mesmas barras de antes: se o Explorer reiniciou no meio, o pedido foi para as antigas.
        let devolvida = !barras.is_empty() && s.barras() == barras && barras.iter().all(|&b| s.visivel(b)) && s.estado().is_some_and(|e| (e ^ alvo) & ABS_AUTOHIDE == 0);
        if devolvida {
            // Se a leitura falhou, a barra voltou, mas a preferência ainda está no arquivo.
            lido?;
            return std::fs::remove_file(arquivo).map_err(|e| format!("não deu para apagar a anotação: {e}"));
        }
    }
    Err("a barra ainda não voltou; a anotação foi mantida".into())
}

/// `None` sem anotação; o padrão se ela está corrompida; erro se existe e não deu para ler.
fn ler(arquivo: &Path) -> Result<Option<u32>, String> {
    let bytes = match std::fs::read(arquivo) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("não deu para ler a anotação da barra: {e}")),
    };
    let estado = serde_json::from_slice::<serde_json::Value>(&bytes).ok().and_then(|v| v["estado"].as_u64());
    Ok(Some(estado.filter(|&e| e <= u64::from(ABS_AUTOHIDE | ABS_ALWAYSONTOP)).map_or(PADRAO, |e| e as u32)))
}

fn anotar(arquivo: &Path, estado: u32) -> std::io::Result<()> {
    if let Some(pasta) = arquivo.parent() {
        std::fs::create_dir_all(pasta)?;
    }
    let temporario = arquivo.with_extension("tmp");
    let mut f = std::fs::File::create(&temporario)?;
    f.write_all(serde_json::json!({ "estado": estado }).to_string().as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&temporario, arquivo)
}

#[cfg(test)]
mod testes;
