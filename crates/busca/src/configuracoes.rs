//! As páginas das Configurações do Windows. Endereços conferidos em
//! learn.microsoft.com/windows/apps/develop/launch/launch-settings; os que só existem no Windows 10 ficaram fora.
use crate::simples;
use doca_idioma::t;
use doca_tipos::{Achado, TipoAchado};

const MAXIMO: usize = 4;

/// Endereço depois de `ms-settings:`, título, onde fica e outros nomes, separados por vírgula.
type Pagina = (&'static str, &'static str, &'static str, &'static str);

#[rustfmt::skip]
const PAGINAS: &[Pagina] = &[
    ("", "Configurações", "", "configuração, ajustes, opções, painel de controle, preferências"),
    ("network-wifi", "Wi-Fi", "Rede e Internet", "wifi, internet, rede sem fio, wireless"),
    ("network-status", "Rede e Internet", "", "conexão, internet"),
    ("network-ethernet", "Ethernet", "Rede e Internet", "rede com fio, cabo de rede, lan, ip, dns"),
    ("network-wifisettings", "Redes conhecidas", "Rede e Internet > Wi-Fi", "esquecer rede, senha do wifi, redes salvas"),
    ("network-vpn", "VPN", "Rede e Internet", "rede privada"),
    ("network-mobilehotspot", "Hotspot móvel", "Rede e Internet", "compartilhar internet, rotear, roteador"),
    ("network-airplanemode", "Modo avião", "Rede e Internet", "desligar redes sem fio"),
    ("network-proxy", "Proxy", "Rede e Internet", "servidor proxy"),
    ("network-advancedsettings", "Configurações avançadas de rede", "Rede e Internet", "adaptadores, redefinir rede, placa de rede, uso de dados"),
    ("bluetooth", "Bluetooth e dispositivos", "", "fone sem fio, parear, emparelhar, conectar dispositivo"),
    ("printers", "Impressoras e scanners", "Bluetooth e dispositivos", "impressora, imprimir, digitalizar, escanear"),
    ("mousetouchpad", "Mouse", "Bluetooth e dispositivos", "ponteiro, botão do mouse, rolagem, velocidade do mouse"),
    ("devices-touchpad", "Touchpad", "Bluetooth e dispositivos", "gestos, painel de toque"),
    ("camera", "Câmeras", "Bluetooth e dispositivos", "webcam"),
    ("usb", "USB", "Bluetooth e dispositivos", "porta usb"),
    ("autoplay", "Reprodução automática", "Bluetooth e dispositivos", "autoplay, pendrive, cartão de memória"),
    ("mobile-devices", "Dispositivos móveis", "Bluetooth e dispositivos", "celular, telefone, vincular ao celular, android, iphone"),
    ("display", "Tela", "Sistema", "monitor, resolução, brilho, escala, orientação, segundo monitor, vídeo, hdr"),
    ("nightlight", "Luz noturna", "Sistema > Tela", "luz azul, brilho, tela amarela, cor da tela"),
    ("display-advancedgraphics", "Elementos gráficos", "Sistema > Tela", "placa de vídeo, gpu, desempenho gráfico"),
    ("sound", "Som", "Sistema", "áudio, volume, alto-falante, microfone, fone de ouvido, caixa de som, saída de som"),
    ("apps-volume", "Mixer de volume", "Sistema > Som", "volume dos aplicativos, som dos aplicativos"),
    ("sound-devices", "Dispositivos de som", "Sistema > Som", "microfone, alto-falantes, todos os dispositivos"),
    ("notifications", "Notificações", "Sistema", "avisos, alertas"),
    ("quiethours", "Foco", "Sistema", "não perturbe, não incomodar, concentração, assistente de foco"),
    ("powersleep", "Energia e bateria", "Sistema", "suspender, suspensão, hibernar, economia de energia, desligar a tela, tempo de tela, bateria"),
    ("batterysaver-usagedetails", "Uso da bateria", "Sistema > Energia e bateria", "consumo de bateria, bateria por aplicativo"),
    ("storagesense", "Armazenamento", "Sistema", "disco, espaço, hd, ssd, limpar disco, memória cheia, arquivos temporários"),
    ("disksandvolumes", "Discos e volumes", "Sistema > Armazenamento", "partição, formatar, gerenciar discos"),
    ("multitasking", "Multitarefa", "Sistema", "ajustar janelas, áreas de trabalho, alt tab, dividir a tela"),
    ("clipboard", "Área de transferência", "Sistema", "copiar e colar, histórico de cópia, copiados"),
    ("project", "Projetar neste computador", "Sistema", "espelhar tela, miracast, transmitir"),
    ("remotedesktop", "Área de Trabalho Remota", "Sistema", "acesso remoto, rdp"),
    ("about", "Sobre", "Sistema", "nome do computador, versão do windows, processador, memória ram, especificações, este computador"),
    ("activation", "Ativação", "Sistema", "chave do produto, licença, ativar windows"),
    ("troubleshoot", "Solução de problemas", "Sistema", "solucionar, conserto, diagnóstico"),
    ("recovery", "Recuperação", "Sistema", "restaurar o pc, formatar o computador, redefinir, resetar"),
    ("personalization", "Personalização", "", "aparência, visual"),
    ("personalization-background", "Tela de fundo", "Personalização", "papel de parede, plano de fundo, wallpaper, imagem de fundo"),
    ("personalization-colors", "Cores", "Personalização", "modo escuro, modo claro, tema escuro, cor de destaque, transparência"),
    ("themes", "Temas", "Personalização", "ícones da área de trabalho, cursor"),
    ("lockscreen", "Tela de bloqueio", "Personalização", "bloquear, proteção de tela, descanso de tela"),
    ("personalization-start", "Iniciar", "Personalização", "menu iniciar"),
    ("taskbar", "Barra de tarefas", "Personalização", "ícones da barra, bandeja, relógio"),
    ("fonts", "Fontes", "Personalização", "letras, tipografia, instalar fonte"),
    ("appsfeatures", "Aplicativos instalados", "Aplicativos", "desinstalar, remover programa, programas, apps, adicionar ou remover"),
    ("defaultapps", "Aplicativos padrão", "Aplicativos", "navegador padrão, abrir com, programa padrão"),
    ("startupapps", "Aplicativos de inicialização", "Aplicativos", "iniciar com o windows, abrir ao ligar, inicialização"),
    ("optionalfeatures", "Recursos opcionais", "Sistema", "recursos do windows, componentes"),
    ("yourinfo", "Suas informações", "Contas", "minha conta, foto da conta, conta microsoft, usuário"),
    ("signinoptions", "Opções de entrada", "Contas", "senha, pin, windows hello, impressão digital, biometria, trocar senha, login"),
    ("otherusers", "Outros usuários", "Contas", "família, adicionar usuário, nova conta, criar conta"),
    ("emailandaccounts", "Email e contas", "Contas", "contas de email, outlook, gmail"),
    ("dateandtime", "Data e hora", "Hora e idioma", "relógio, fuso horário, horário, calendário"),
    ("regionlanguage", "Idioma e região", "Hora e idioma", "língua, português, inglês, teclado, traduzir o windows, layout do teclado"),
    ("typing", "Digitação", "Hora e idioma", "teclado, corretor, correção automática, sugestões de texto"),
    ("speech", "Fala", "Hora e idioma", "voz, reconhecimento de fala"),
    ("gaming-gamemode", "Modo de Jogo", "Jogos", "game mode, jogar"),
    ("gaming-gamebar", "Game Bar", "Jogos", "xbox, barra de jogos, controle"),
    ("gaming-gamedvr", "Capturas", "Jogos", "gravar tela, gravar jogo, clipes"),
    ("easeofaccess-display", "Tamanho do texto", "Acessibilidade", "letra maior, aumentar letra, fonte grande, acessibilidade"),
    ("easeofaccess-magnifier", "Lupa", "Acessibilidade", "ampliar, zoom, aumentar a tela"),
    ("easeofaccess-narrator", "Narrador", "Acessibilidade", "leitor de tela, ler em voz alta"),
    ("easeofaccess-visualeffects", "Efeitos visuais", "Acessibilidade", "animações, transparência, barra de rolagem"),
    ("easeofaccess-highcontrast", "Temas de contraste", "Acessibilidade", "alto contraste"),
    ("easeofaccess-keyboard", "Teclado", "Acessibilidade", "teclas de aderência, teclado virtual, print screen"),
    ("privacy", "Privacidade e segurança", "", "permissões, anúncios"),
    ("privacy-microphone", "Acesso ao microfone", "Privacidade e segurança", "permissão do microfone"),
    ("privacy-webcam", "Acesso à câmera", "Privacidade e segurança", "permissão da câmera, webcam"),
    ("privacy-location", "Localização", "Privacidade e segurança", "gps, permissão de localização"),
    ("windowsdefender", "Segurança do Windows", "Privacidade e segurança", "antivírus, defender, firewall, vírus, proteção"),
    ("search", "Pesquisa", "Privacidade e segurança", "busca do windows, indexação, índice"),
    ("developers", "Para desenvolvedores", "Sistema", "modo de desenvolvedor, programador, sudo"),
    ("windowsupdate", "Windows Update", "", "atualização, atualizar, atualizações, update"),
    ("windowsupdate-history", "Histórico de atualizações", "Windows Update", "desinstalar atualização, atualizações instaladas"),
];

/// O título e os outros nomes na língua de agora, já por `simples`.
fn nomes(p: &Pagina) -> (String, Vec<String>) {
    (simples(t(p.1)), t(p.3).split(',').map(simples).collect())
}

fn endereco(p: &Pagina) -> String {
    format!("ms-settings:{}", p.0)
}

pub fn existe(id: &str) -> bool {
    PAGINAS.iter().any(|p| endereco(p) == id)
}

/// Menor é melhor. `busca` já passou por `simples` e pode ter mais de uma palavra, em qualquer ordem.
fn nota((titulo, nomes): &(String, Vec<String>), busca: &str) -> Option<u8> {
    // Sem espaços entre as palavras, a do meio só se acha assim.
    let comeca = |b: &str| titulo.split(' ').chain(nomes.iter().flat_map(|n| n.split(' '))).any(|n| n.starts_with(b) || !b.is_ascii() && n.contains(b));
    match () {
        _ if titulo == busca => Some(0),
        _ if nomes.iter().any(|n| n == busca) => Some(1),
        _ if titulo.starts_with(busca) => Some(2),
        _ if nomes.iter().any(|n| n.starts_with(busca)) => Some(3),
        _ => busca.split(' ').all(|b| b.len() > 1 && comeca(b)).then_some(4),
    }
}

/// "mudar a senha" procura "senha". Vazio se só havia palavras assim.
fn sem_enfeite(busca: &str) -> String {
    let enfeites = t("a o as os de do da configurar configuracao configuracoes mudar");
    busca.split(' ').filter(|b| !enfeites.split(' ').any(|e| e == *b)).collect::<Vec<_>>().join(" ")
}

pub fn procurar(texto: &str) -> Vec<Achado> {
    let busca = simples(texto);
    // Uma letra sozinha casaria com quase tudo; um ideograma, não.
    if busca.len() < 2 {
        return vec![];
    }
    let curta = sem_enfeite(&busca);
    let buscas: Vec<&str> = [busca.as_str(), &curta].into_iter().filter(|b| b.len() > 1).collect();
    let mut v: Vec<(u8, &Pagina)> = PAGINAS
        .iter()
        .filter_map(|p| {
            let n = nomes(p);
            Some((buscas.iter().filter_map(|b| nota(&n, b)).min()?, p))
        })
        .collect();
    v.sort_by_key(|(n, _)| *n);
    v.iter()
        .take(MAXIMO)
        .map(|(_, p)| Achado {
            id: endereco(p),
            titulo: t(p.1).into(),
            detalhe: std::iter::once("Configurações").chain(p.2.split(" > ").filter(|p| !p.is_empty())).map(t).collect::<Vec<_>>().join(" > "),
            tipo: TipoAchado::Configuracao,
            icone: None,
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn acha_pelos_nomes_do_dia_a_dia() {
        for (t, id) in [
            ("wifi", "network-wifi"),
            ("Wi-Fi", "network-wifi"),
            ("internet", "network-wifi"),
            ("blue", "bluetooth"),
            ("tela", "display"),
            ("BRILHO", "display"),
            ("som", "sound"),
            ("microfone", "sound"),
            ("aplicativos", "appsfeatures"),
            ("desinstalar", "appsfeatures"),
            ("atualizacao", "windowsupdate"),
            ("Atualização", "windowsupdate"),
            ("energia", "powersleep"),
            ("impressora", "printers"),
            ("teclado", "easeofaccess-keyboard"),
            ("idioma", "regionlanguage"),
            ("data", "dateandtime"),
            ("privacidade", "privacy"),
            ("papel de parede", "personalization-background"),
            ("mudar a senha", "signinoptions"),
            ("configurações de som", "sound"),
            ("configurações", ""),
        ] {
            assert_eq!(procurar(t).first().map(|a| a.id.clone()), Some(format!("ms-settings:{id}")), "{t}");
        }
        for t in ["", "w", " - ", "xqz", "de"] {
            assert!(procurar(t).len() <= if t == "de" { MAXIMO } else { 0 }, "{t}");
        }
        assert_eq!(procurar("a tela").len(), MAXIMO);
    }

    #[test]
    fn tudo_tem_traducao() {
        let textos = PAGINAS.iter().flat_map(|p| p.2.split(" > ").chain([p.1, p.3])).filter(|s| !s.is_empty());
        let mut faltam: Vec<_> = textos.filter(|s| !doca_idioma::falta(s).is_empty()).collect();
        faltam.sort();
        faltam.dedup();
        assert!(faltam.is_empty(), "{faltam:#?}");
    }

    #[test]
    fn tabela_sem_repeticao_e_so_com_enderecos_simples() {
        let mut ids: Vec<_> = PAGINAS.iter().map(|p| p.0).collect();
        assert!(ids.iter().all(|i| i.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')));
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), PAGINAS.len());
        assert!(existe("ms-settings:sound") && !existe("ms-settings:sound ") && !existe("ms-settings:x") && !existe("calc.exe"));
    }
}
