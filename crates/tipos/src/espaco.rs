//! Os espaços: programas abertos e o lugar das janelas deles, para remontar tudo depois.
use crate::App;
use serde::{Deserialize, Serialize};

/// O que distingue um espaço posto na dock, no começo do `id`.
const ESPACO: &str = "espaco:";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Espaco {
    pub id: u32,
    pub nome: String,
    /// A da frente primeiro.
    pub janelas: Vec<JanelaSalva>,
}

/// De propósito sem título, documento ou linha de comando: isto vai para o disco.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JanelaSalva {
    pub app: App,
    pub lugar: LugarDaJanela,
}

/// O que se vê da janela, em partes da área de trabalho do monitor: assim vale em outra resolução ou escala.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LugarDaJanela {
    pub monitor: String,
    pub x: f32,
    pub y: f32,
    pub largura: f32,
    pub altura: f32,
    pub modo: ModoDaJanela,
}

/// Fora do `Normal`, o lugar é o de quando ela for restaurada.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModoDaJanela {
    Normal,
    Maximizada,
    Minimizada,
}

/// O texto é o `id` do ícone do espaço.
#[derive(Clone, Debug, PartialEq)]
pub enum PedidoEspaco {
    /// Um novo, com o que está aberto.
    Salvar,
    /// Este, com o que está aberto agora.
    Atualizar(String),
    Renomear(String, String),
    Apagar(String),
}

impl Espaco {
    /// O ícone dele na dock.
    pub fn app(&self) -> App {
        App { id: format!("{ESPACO}{}", self.id), nome: self.nome.clone(), exe: None }
    }
}

impl App {
    pub fn espaco(&self) -> bool {
        self.id.starts_with(ESPACO)
    }
}
