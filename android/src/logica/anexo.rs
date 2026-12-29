//! Imagem que veio da galeria: chega da WebView em base64, é conferida pelos primeiros bytes,
//! ganha um nome que não existe e é gravada na raiz do cofre (onde o app de mesa também grava),
//! pela mesma escrita atômica das notas. A sincronização a leva como qualquer outro arquivo.

use super::cofre::{Cofre, explicar};
use super::leitura::LIMITE_IMAGEM;

/// Os bytes de um base64 comum (com `=`, sem quebras). `None` se não é base64.
pub fn decodificar_base64(texto: &str) -> Option<Vec<u8>> {
    let b = texto.as_bytes();
    if !b.len().is_multiple_of(4) {
        return None;
    }
    let sobra = b.iter().rev().take(2).take_while(|&&c| c == b'=').count();
    let mut saida = Vec::with_capacity(b.len() / 4 * 3);
    let (mut acumulado, mut bits) = (0u32, 0u32);
    for &c in &b[..b.len() - sobra] {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acumulado = (acumulado << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            saida.push((acumulado >> bits) as u8);
        }
    }
    Some(saida)
}

/// A extensão pelo conteúdo (só o que a Leitura desenha).
fn extensao(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if b.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("jpg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("gif")
    } else if b.len() > 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// Grava a imagem e devolve o nome do arquivo (para o `![[nome]]`). `carimbo` é a data e hora
/// que entram no nome. O erro vem em português, pronto para a tela.
pub fn gravar_imagem(cofre: &Cofre, base64: &str, carimbo: &str) -> Result<String, String> {
    let grande = || "A imagem passa de 3 MB e não foi inserida.".to_string();
    // Antes de decodificar: nada gigante vira um segundo buffer.
    if base64.len() as u64 > LIMITE_IMAGEM / 3 * 4 + 8 {
        return Err(grande());
    }
    let bytes = decodificar_base64(base64)
        .ok_or_else(|| "A imagem chegou incompleta e não foi inserida.".to_string())?;
    if bytes.len() as u64 > LIMITE_IMAGEM {
        return Err(grande());
    }
    let ext = extensao(&bytes).ok_or_else(|| {
        "Esse formato de imagem não é aceito (use PNG, JPEG, GIF ou WebP).".to_string()
    })?;
    cofre
        .gravar_anexo(&format!("Imagem {carimbo}"), ext, &bytes)
        .map_err(|e| format!("Não consegui gravar a imagem: {}", explicar(&e)))
}

#[cfg(test)]
mod testes {
    use super::*;

    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

    fn cofre() -> (tempfile::TempDir, Cofre) {
        let t = tempfile::tempdir().unwrap();
        let c = Cofre::abrir(t.path().join("Cofre")).unwrap();
        (t, c)
    }

    #[test]
    fn base64_de_todos_os_tamanhos() {
        for (texto, bytes) in [
            ("", &b""[..]),
            ("Zg==", b"f"),
            ("Zm8=", b"fo"),
            ("Zm9v", b"foo"),
            ("Zm9vYmFy", b"foobar"),
            ("AP8Q", &[0, 255, 16]),
        ] {
            assert_eq!(decodificar_base64(texto).as_deref(), Some(bytes), "{texto}");
        }
        for ruim in ["a", "abc", "ab!=", "a===", "=abc", "ab\ncd"] {
            assert_eq!(decodificar_base64(ruim), None, "{ruim:?}");
        }
    }

    #[test]
    fn grava_na_raiz_sem_nunca_sobrescrever() {
        let (_t, c) = cofre();
        let um = gravar_imagem(&c, PNG, "2026-12-29 101500").unwrap();
        assert_eq!(um, "Imagem 2026-12-29 101500.png");
        std::fs::write(c.raiz().join(&um), b"outra coisa").unwrap();
        let dois = gravar_imagem(&c, PNG, "2026-12-29 101500").unwrap();
        assert_eq!(dois, "Imagem 2026-12-29 101500 2.png");
        assert_eq!(std::fs::read(c.raiz().join(&um)).unwrap(), b"outra coisa");
        assert_eq!(
            std::fs::read(c.raiz().join(&dois)).unwrap(),
            decodificar_base64(PNG).unwrap()
        );
    }

    #[test]
    fn recusa_o_que_nao_e_imagem_ou_e_grande_sem_gravar() {
        let (_t, c) = cofre();
        for (dados, trecho) in [
            ("Zm9vYmFy".to_string(), "formato"),
            ("isto não é base64".to_string(), "incompleta"),
            ("A".repeat(5 * 1024 * 1024), "3 MB"),
        ] {
            let erro = gravar_imagem(&c, &dados, "x").unwrap_err();
            assert!(erro.contains(trecho), "{erro}");
        }
        assert_eq!(std::fs::read_dir(c.raiz()).unwrap().count(), 0);
    }
}
