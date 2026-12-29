//! A língua vale para o processo inteiro, então este teste mora sozinho.
use doca_types::{HitKind, Language};

#[test]
fn finds_the_settings_and_the_timer_in_each_language() {
    for (tongue, cases, timer) in [
        (Language::English, [("display", "display"), ("wallpaper", "personalization-background"), ("change my password", "signinoptions")], "countdown 5 min"),
        (Language::Spanish, [("pantalla", "display"), ("fondo de pantalla", "personalization-background"), ("cambiar la contraseña", "signinoptions")], "temporizador 5 min"),
        (Language::French, [("affichage", "display"), ("fond d'écran", "personalization-background"), ("changer le mot de passe", "signinoptions")], "minuteur 5 min"),
        (Language::German, [("bildschirm", "display"), ("hintergrundbild", "personalization-background"), ("passwort ändern", "signinoptions")], "timer 5 Minuten"),
        (Language::Japanese, [("ディスプレイ", "display"), ("壁紙", "personalization-background"), ("パスワード", "signinoptions")], "タイマー5分"),
        (Language::Chinese, [("屏幕", "display"), ("壁纸", "personalization-background"), ("修改密码", "signinoptions")], "倒计时5分钟"),
        (Language::Korean, [("디스플레이", "display"), ("배경 화면", "personalization-background"), ("비밀번호 변경", "signinoptions")], "타이머 5분"),
    ] {
        doca_i18n::set_value(tongue);
        for (text, id) in cases {
            let v = doca_search::search(text, &|| true);
            let first_one = v.iter().find(|a| a.kind == HitKind::SettingPage);
            assert_eq!(first_one.map(|a| a.id.as_str()), Some(format!("ms-settings:{id}").as_str()), "{text}");
        }
        assert_eq!(doca_search::search(timer, &|| true).first().map(|a| a.id.clone()), Some("timer:300".into()), "{timer}");
    }
}
