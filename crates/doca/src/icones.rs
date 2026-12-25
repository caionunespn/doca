//! Os ícones guardados em disco, porque o Windows leva segundos para desenhar todos.
use doca_tipos::{App, Imagem};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Um programa da loja troca de ícone sem que dê para notar; estes são refeitos de tempos em tempos.
const VALIDADE: Duration = Duration::from_secs(7 * 24 * 3600);

/// O ícone guardado ou, se não há ou o programa foi atualizado, o de `desenhar`, que passa a ser o guardado.
pub fn obter(pasta: &Path, app: &App, lado: u32, desenhar: impl Fn(&App, u32) -> Option<Imagem>) -> Option<Imagem> {
    // O da Lixeira muda quando ela enche ou esvazia.
    if app.lixeira() {
        return desenhar(app, lado);
    }
    let arquivo = arquivo(pasta, app);
    let versao = versao(app);
    if let Some(bgra) = ler(&arquivo, versao, lado) {
        return Some(Imagem { largura: lado, altura: lado, bgra });
    }
    let imagem = desenhar(app, lado)?;
    // Sem conseguir guardar, o ícone só demora de novo na próxima vez.
    let _ = std::fs::create_dir_all(pasta).and_then(|()| std::fs::write(&arquivo, [&versao.to_le_bytes(), imagem.bgra.as_slice()].concat()));
    Some(imagem)
}

fn arquivo(pasta: &Path, app: &App) -> PathBuf {
    let mut h = DefaultHasher::new();
    app.id.hash(&mut h);
    pasta.join(format!("{:016x}.icone", h.finish()))
}

/// Quando o executável mudou pela última vez.
fn versao(app: &App) -> u64 {
    let mudou = app.exe.as_ref().and_then(|e| std::fs::metadata(e).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok());
    mudou.map_or(0, |d| d.as_secs())
}

fn ler(arquivo: &Path, versao: u64, lado: u32) -> Option<Vec<u8>> {
    let idade = SystemTime::now().duration_since(std::fs::metadata(arquivo).ok()?.modified().ok()?).unwrap_or_default();
    let mut bytes = std::fs::read(arquivo).ok()?;
    let serve = idade < VALIDADE && bytes.len() == 8 + (lado * lado * 4) as usize && bytes[..8] == versao.to_le_bytes();
    serve.then(|| bytes.split_off(8))
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn desenha_uma_vez_e_de_novo_quando_o_programa_muda() {
        let pasta = std::env::temp_dir().join(format!("doca-icones-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let exe = pasta.join("a.exe");
        std::fs::write(&exe, "").unwrap();
        let app = App { id: "a".into(), nome: "a".into(), exe: Some(exe.clone()) };
        let vezes = Cell::new(0);
        let pede = |lado| {
            obter(&pasta, &app, lado, |_, l| {
                vezes.set(vezes.get() + 1);
                Some(Imagem { largura: l, altura: l, bgra: vec![7; (l * l * 4) as usize] })
            })
        };
        assert_eq!(pede(2), pede(2));
        assert_eq!(vezes.get(), 1);
        let depois = SystemTime::now() + Duration::from_secs(60);
        std::fs::File::options().write(true).open(&exe).unwrap().set_modified(depois).unwrap();
        pede(2);
        assert_eq!(vezes.get(), 2);
        pede(4);
        assert_eq!(vezes.get(), 3);
        std::fs::remove_dir_all(pasta).unwrap();
    }
}
