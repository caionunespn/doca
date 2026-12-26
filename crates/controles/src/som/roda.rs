//! A roda sobre o ícone de um programa: muda de uma vez todas as sessões de som dele.
use super::*;
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};

/// Muda o volume do programa que tem um destes nomes (AUMID ou caminho) e devolve como ficou, ou `None` se ele não
/// está com o som aberto. Cada passo vale 2%.
pub fn rodar_programa(nomes: &[String], passos: f32) -> Result<Option<Volume>> {
    let (_, _, sessoes) = levantar(&enumerador()?, |_| {})?;
    let dele: Vec<_> = sessoes.iter().filter(|s| pertence(&s.id, nomes, || unsafe { hospedeiro(s.controle.GetProcessId().ok()?) })).filter_map(|s| Some((s.ler()?, &s.volume))).collect();
    // Com o mesmo id, viram um programa só.
    let Some(visto) = agrupar(dele.iter().map(|(l, _)| Lida { id: String::new(), ..l.clone() })).pop() else { return Ok(None) };
    let novo = rodado(Volume { nivel: visto.nivel, mudo: visto.mudo }, passos);
    // Uma sessão que acabou de fechar não impede as outras.
    let mudar = |s: &ISimpleAudioVolume| unsafe { s.SetMasterVolume(novo.nivel, std::ptr::null()).and_then(|_| s.SetMute(novo.mudo, std::ptr::null())) };
    let mudaram = dele.iter().filter(|(_, s)| mudar(s).is_ok()).count();
    Ok((mudaram > 0).then_some(novo))
}

/// Subir tira do mudo; descer, não.
fn rodado(v: Volume, passos: f32) -> Volume {
    Volume { nivel: (v.nivel + passos * 0.02).clamp(0.0, 1.0), mudo: v.mudo && passos <= 0.0 }
}

/// O WebView2 toca num processo da Microsoft, igual em todos os programas: vale quem o abriu.
fn pertence(sessao: &str, nomes: &[String], hospedeiro: impl FnOnce() -> Option<String>) -> bool {
    let tem = |id: &str| nomes.iter().any(|n| n.eq_ignore_ascii_case(id));
    tem(sessao) || (webview(sessao) && hospedeiro().is_some_and(|h| tem(&h)))
}

fn webview(id: &str) -> bool {
    Path::new(id).file_name().is_some_and(|n| n.eq_ignore_ascii_case("msedgewebview2.exe"))
}

/// O primeiro programa acima deste processo que não é o WebView2.
fn hospedeiro(mut processo: u32) -> Option<String> {
    let pais = pais().ok()?;
    // A cadeia de verdade tem dois ou três; o limite é para um número reaproveitado que feche um círculo.
    for _ in 0..6 {
        processo = *pais.get(&processo)?;
        let id = programa(processo)?;
        if !webview(&id) {
            return Some(id);
        }
    }
    None
}

fn pais() -> Result<HashMap<u32, u32>> {
    unsafe {
        let foto = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut v = HashMap::new();
        let mut tem = Process32FirstW(foto, &mut p);
        while tem.is_ok() {
            v.insert(p.th32ProcessID, p.th32ParentProcessID);
            tem = Process32NextW(foto, &mut p);
        }
        let _ = CloseHandle(foto);
        Ok(v)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn casa_o_programa_com_a_sessao() {
        let nomes = ["Musica_x!App".to_string(), r"C:\Musica\Musica.exe".into()];
        let sem = || panic!("só o WebView2 precisa de quem o abriu");
        assert!(pertence("musica_X!app", &nomes, sem) && pertence(r"c:\musica\MUSICA.EXE", &nomes, sem));
        assert!(!pertence(r"C:\Outra\Musica.exe", &nomes, sem) && !pertence(SISTEMA, &nomes, sem));
        let web = r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application\1\msedgewebview2.exe";
        assert!(pertence(web, &nomes, || Some(r"C:\Musica\musica.exe".into())));
        assert!(!pertence(web, &nomes, || Some(r"C:\outro.exe".into())) && !pertence(web, &nomes, || None));
    }

    #[test]
    fn dois_por_cento_e_o_mudo() {
        let v = |nivel, mudo| Volume { nivel, mudo };
        let perto = |a: Volume, b: Volume| (a.nivel - b.nivel).abs() < 1e-5 && a.mudo == b.mudo;
        assert!(perto(rodado(v(0.5, false), 3.0), v(0.56, false)));
        assert!(perto(rodado(v(0.01, false), -1.0), v(0.0, false)) && perto(rodado(v(0.99, false), 5.0), v(1.0, false)));
        assert!(perto(rodado(v(0.5, true), 1.0), v(0.52, false)) && perto(rodado(v(0.5, true), -1.0), v(0.48, true)));
    }

    #[test]
    fn o_pai_deste_processo_aparece() {
        crate::com();
        assert!(pais().unwrap().contains_key(&std::process::id()));
    }
}
