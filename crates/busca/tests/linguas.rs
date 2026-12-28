//! A língua vale para o processo inteiro, então este teste mora sozinho.
use doca_tipos::{Idioma, TipoAchado};

#[test]
fn acha_as_configuracoes_e_o_timer_em_cada_lingua() {
    for (lingua, casos, timer) in [
        (Idioma::Ingles, [("display", "display"), ("wallpaper", "personalization-background"), ("change my password", "signinoptions")], "countdown 5 min"),
        (Idioma::Espanhol, [("pantalla", "display"), ("fondo de pantalla", "personalization-background"), ("cambiar la contraseña", "signinoptions")], "temporizador 5 min"),
        (Idioma::Frances, [("affichage", "display"), ("fond d'écran", "personalization-background"), ("changer le mot de passe", "signinoptions")], "minuteur 5 min"),
        (Idioma::Alemao, [("bildschirm", "display"), ("hintergrundbild", "personalization-background"), ("passwort ändern", "signinoptions")], "timer 5 Minuten"),
        (Idioma::Japones, [("ディスプレイ", "display"), ("壁紙", "personalization-background"), ("パスワード", "signinoptions")], "タイマー5分"),
        (Idioma::Chines, [("屏幕", "display"), ("壁纸", "personalization-background"), ("修改密码", "signinoptions")], "倒计时5分钟"),
        (Idioma::Coreano, [("디스플레이", "display"), ("배경 화면", "personalization-background"), ("비밀번호 변경", "signinoptions")], "타이머 5분"),
    ] {
        doca_idioma::definir(lingua);
        for (texto, id) in casos {
            let v = doca_busca::buscar(texto, &|| true);
            let primeira = v.iter().find(|a| a.tipo == TipoAchado::Configuracao);
            assert_eq!(primeira.map(|a| a.id.as_str()), Some(format!("ms-settings:{id}").as_str()), "{texto}");
        }
        assert_eq!(doca_busca::buscar(timer, &|| true).first().map(|a| a.id.clone()), Some("timer:300".into()), "{timer}");
    }
}
