//! Um texto de uma linha com cursor, seleção e desfazer: as buscas e o nome da pasta. Não desenha nada.
//! O que sai daqui é zerado: a busca dos copiados pode repetir algo secreto.
use std::ops::Range;

/// As posições são em bytes, sempre no limite de um caractere.
#[derive(Clone, Default, PartialEq)]
pub struct Edicao {
    pub texto: String,
    pub cursor: usize,
    /// A outra ponta da seleção; igual ao cursor quando não há nenhuma.
    ancora: usize,
    antes: Vec<(String, usize, usize)>,
}

/// Escrita volátil: uma comum em memória que ninguém mais lê o compilador pode tirar.
fn zerar(s: &mut String) {
    // SAFETY: zeros são UTF-8 válido.
    for b in unsafe { s.as_bytes_mut() } {
        unsafe { std::ptr::write_volatile(b, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    s.clear();
}

impl Drop for Edicao {
    fn drop(&mut self) {
        zerar(&mut self.texto);
        self.antes.iter_mut().for_each(|a| zerar(&mut a.0));
    }
}

impl Edicao {
    /// Com o cursor no fim.
    pub fn nova(texto: String) -> Edicao {
        let fim = texto.len();
        Edicao { texto, cursor: fim, ancora: fim, antes: vec![] }
    }
    pub fn selecao(&self) -> Range<usize> {
        self.cursor.min(self.ancora)..self.cursor.max(self.ancora)
    }
    pub fn selecionado(&self) -> &str {
        &self.texto[self.selecao()]
    }
    /// Sem seleção e com o cursor no fim, onde as setas dos lados não têm o que fazer.
    pub fn no_fim(&self) -> bool {
        self.selecao() == (self.texto.len()..self.texto.len())
    }
    fn trocar(&mut self, onde: Range<usize>, por: &str) {
        // Já do tamanho certo: crescer deixaria uma cópia para trás.
        let mut novo = String::with_capacity(self.texto.len() + por.len());
        novo.extend([&self.texto[..onde.start], por, &self.texto[onde.end..]]);
        self.antes.push((std::mem::replace(&mut self.texto, novo), self.cursor, self.ancora));
        self.cursor = onde.start + por.len();
        self.ancora = self.cursor;
    }
    /// No lugar da seleção, até o texto ter `maximo` letras. Todos daqui para baixo dizem se algo mudou.
    pub fn inserir(&mut self, s: &str, maximo: usize) -> bool {
        let ficam = self.texto.chars().count() - self.selecionado().chars().count();
        let mut novo = String::with_capacity(s.len());
        novo.extend(s.chars().filter(|c| !c.is_control()).take(maximo.saturating_sub(ficam)));
        let tem = !novo.is_empty();
        if tem {
            self.trocar(self.selecao(), &novo);
        }
        zerar(&mut novo);
        tem
    }
    /// O que se colou, numa linha só.
    pub fn colar(&mut self, mut s: String, maximo: usize) -> bool {
        let mut linha = String::with_capacity(s.len());
        for p in s.split_whitespace() {
            linha.extend([if linha.is_empty() { "" } else { " " }, p]);
        }
        let mudou = self.inserir(&linha, maximo);
        zerar(&mut linha);
        zerar(&mut s);
        mudou
    }
    /// A seleção ou, sem ela, a letra ou palavra ao lado do cursor.
    pub fn apagar(&mut self, frente: bool, palavra: bool) -> bool {
        let mut onde = self.selecao();
        if onde.is_empty() {
            let ate = self.vizinho(frente, palavra);
            onde = ate.min(self.cursor)..ate.max(self.cursor);
        }
        let tem = !onde.is_empty();
        if tem {
            self.trocar(onde, "");
        }
        tem
    }
    pub fn desfazer(&mut self) -> bool {
        let Some(a) = self.antes.pop() else { return false };
        zerar(&mut self.texto);
        (self.texto, self.cursor, self.ancora) = a;
        true
    }
    pub fn selecionar_tudo(&mut self) -> bool {
        let antes = self.selecao();
        (self.ancora, self.cursor) = (0, self.texto.len());
        antes != self.selecao()
    }
    /// `marcar` estica a seleção até lá.
    pub fn ir(&mut self, para: usize, marcar: bool) -> bool {
        let antes = (self.cursor, self.ancora);
        self.cursor = para;
        if !marcar {
            self.ancora = para;
        }
        antes != (self.cursor, self.ancora)
    }
    /// Mexe por `f` numa busca, onde só espaços valem como nada. Diz se algo mudou, nem que só o cursor.
    pub fn numa_busca(&mut self, f: impl FnOnce(&mut Edicao) -> bool) -> bool {
        let antes = self.clone();
        if !f(self) {
            return false;
        }
        if self.texto.trim().is_empty() {
            zerar(&mut self.texto);
            (self.cursor, self.ancora) = (0, 0);
        }
        let mudou = (&self.texto, self.cursor, self.ancora) != (&antes.texto, antes.cursor, antes.ancora);
        if !mudou {
            *self = antes;
        }
        mudou
    }
    pub fn andar(&mut self, frente: bool, palavra: bool, marcar: bool) -> bool {
        let s = self.selecao();
        let para = match (s.is_empty() || marcar || palavra, frente) {
            (true, _) => self.vizinho(frente, palavra),
            (_, true) => s.end,
            _ => s.start,
        };
        self.ir(para, marcar)
    }
    fn vizinho(&self, frente: bool, palavra: bool) -> usize {
        let (atras, adiante) = self.texto.split_at(self.cursor);
        match (frente, palavra) {
            (false, false) => atras.char_indices().next_back().map_or(0, |(i, _)| i),
            (false, true) => atras.trim_end().rfind(' ').map_or(0, |i| i + 1),
            (true, false) => self.cursor + adiante.chars().next().map_or(0, char::len_utf8),
            (true, true) => self.texto.len() - adiante.trim_start_matches(|c| c != ' ').trim_start().len(),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn escrever_por_cima_e_apagar() {
        let mut e = Edicao::nova("Pasta".into());
        e.selecionar_tudo();
        assert!(!e.inserir("\r", 40) && e.selecionado() == "Pasta");
        assert!(e.inserir("J", 40) && e.inserir("á", 40) && e.texto == "Já" && e.no_fim());
        assert!(e.apagar(false, false) && e.texto == "J" && e.apagar(false, true) && !e.apagar(false, false));
    }

    #[test]
    fn cursor_no_meio() {
        let mut e = Edicao::default();
        assert!(e.inserir("ação já feita", 64));
        assert!(e.andar(false, true, false) && &e.texto[e.cursor..] == "feita");
        assert!(e.andar(false, true, true) && e.selecionado() == "já ");
        assert!(e.andar(true, false, false) && &e.texto[e.cursor..] == "feita", "sem Shift, vai à ponta da seleção");
        assert!(e.ir(0, false) && e.andar(true, false, false) && e.apagar(true, false) && e.texto == "aão já feita");
        assert!(e.apagar(true, true) && e.texto == "ajá feita");
        assert!(e.inserir("çã", 10) && e.texto == "açjá feita", "só cabe uma");
        assert!(e.desfazer() && e.desfazer() && e.desfazer() && e.texto == "ação já feita");
        assert!(e.desfazer() && e.texto.is_empty() && !e.desfazer());
    }

    #[test]
    fn colar_sobre_a_selecao_conta_o_que_sai() {
        let mut e = Edicao::default();
        e.inserir("abcd", 4);
        assert!(!e.inserir("x", 4) && e.selecionar_tudo() && !e.selecionar_tudo() && e.colar(" w  x\nyz".into(), 4) && e.texto == "w x ");
        assert!(!e.numa_busca(|e| e.ir(4, false)));
        e.selecionar_tudo();
        assert!(e.numa_busca(|e| e.inserir(" ", 4)) && e.texto.is_empty() && !e.numa_busca(|e| e.inserir(" ", 4)));
    }
}
