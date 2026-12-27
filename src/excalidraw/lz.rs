//! LZ-String em base64 (`compressToBase64` e `decompressFromBase64` da biblioteca
//! pieroxy/lz-string, a mesma que o plugin do Obsidian usa). Escrito por nós a partir do algoritmo
//! público, sem crate novo, sobre unidades UTF-16 como o JavaScript.

use super::ErroDesenho;
use std::collections::HashMap;

/// Maior largura de código aceita, em bits. O dicionário de um fluxo honesto de 64 MB nunca passa
/// de 2^24 entradas; acima disso o arquivo é lixo ou malicioso.
pub const LIMITE_LARGURA_CODIGO: u32 = 24;
/// Maior tamanho do texto descomprimido, em unidades UTF-16 (o que o JavaScript conta).
pub const LIMITE_DESCOMPRIMIDO: usize = 64 * 1024 * 1024;

/// Descomprime um texto em base64 do LZ-String. Aceita espaços, tabulações e quebras de linha
/// no meio (o plugin corta o texto em linhas de 256 caracteres) e `=` de enchimento no fim.
pub fn descomprimir_base64(entrada: &str) -> Result<String, ErroDesenho> {
    descomprimir_base64_com_limites(entrada, LIMITE_LARGURA_CODIGO, LIMITE_DESCOMPRIMIDO)
}

pub(crate) fn descomprimir_base64_com_limites(
    entrada: &str,
    largura_max: u32,
    unidades_max: usize,
) -> Result<String, ErroDesenho> {
    let valores = valores_do_alfabeto(entrada)?;
    if valores.is_empty() {
        return Ok(String::new());
    }
    let unidades = descomprimir_unidades(&valores, largura_max, unidades_max)?;
    String::from_utf16(&unidades).map_err(|_| ErroDesenho::TextoInvalido)
}

/// Comprime um texto como o `LZString.compressToBase64` do JavaScript, byte a byte: o mesmo
/// dicionário sobre unidades UTF-16 (um emoji são duas) e o mesmo `=` de enchimento.
pub fn comprimir_base64(entrada: &str) -> String {
    let mut escritor = Escritor {
        saida: String::new(),
        atual: 0,
        cheios: 0,
    };
    let mut dicionario = Dicionario::novo();
    // O código do trecho que já está no dicionário e ainda não foi escrito.
    let mut trecho: Option<u32> = None;
    for unidade in entrada.encode_utf16() {
        let letra = dicionario.letra(unidade);
        let Some(anterior) = trecho else {
            trecho = Some(letra);
            continue;
        };
        if let Some(&par) = dicionario.pares.get(&(anterior, unidade)) {
            trecho = Some(par);
        } else {
            dicionario.emitir(anterior, &mut escritor);
            dicionario
                .pares
                .insert((anterior, unidade), dicionario.proximo);
            dicionario.proximo += 1;
            trecho = Some(letra);
        }
    }
    if let Some(anterior) = trecho {
        dicionario.emitir(anterior, &mut escritor);
    }
    // Fim do fluxo (código 2) e a última letra completada com zeros.
    escritor.bits(2, dicionario.largura);
    escritor.fechar();
    let mut saida = escritor.saida;
    while !saida.len().is_multiple_of(4) {
        saida.push('=');
    }
    saida
}

/// Junta os bits em letras de seis, do mais forte para o mais fraco.
struct Escritor {
    saida: String,
    atual: u8,
    cheios: u8,
}

impl Escritor {
    fn bit(&mut self, bit: u32) {
        self.atual = (self.atual << 1) | (bit & 1) as u8;
        self.cheios += 1;
        if self.cheios == 6 {
            self.saida
                .push(char::from(ALFABETO[usize::from(self.atual)]));
            self.atual = 0;
            self.cheios = 0;
        }
    }

    /// Escreve um código, do bit menos significativo para o mais.
    fn bits(&mut self, mut codigo: u32, quantos: u32) {
        for _ in 0..quantos {
            self.bit(codigo);
            codigo >>= 1;
        }
    }

    /// Como o JavaScript: sempre sai pelo menos mais um zero, até fechar uma letra.
    fn fechar(&mut self) {
        loop {
            self.bit(0);
            if self.cheios == 0 {
                break;
            }
        }
    }
}

/// O dicionário do compressor: cada trecho é um código; um trecho maior é (código, mais uma
/// unidade). Os códigos 0, 1 e 2 são "literal de 8 bits", "literal de 16 bits" e "fim".
struct Dicionario {
    letras: HashMap<u16, u32>,
    pares: HashMap<(u32, u16), u32>,
    /// Letras que já têm código mas ainda não foram escritas por extenso no fluxo.
    a_criar: HashMap<u32, u16>,
    proximo: u32,
    ate_alargar: u64,
    largura: u32,
}

impl Dicionario {
    fn novo() -> Self {
        Dicionario {
            letras: HashMap::new(),
            pares: HashMap::new(),
            a_criar: HashMap::new(),
            proximo: 3,
            ate_alargar: 2,
            largura: 2,
        }
    }

    fn letra(&mut self, unidade: u16) -> u32 {
        if let Some(&codigo) = self.letras.get(&unidade) {
            return codigo;
        }
        let codigo = self.proximo;
        self.proximo += 1;
        self.letras.insert(unidade, codigo);
        self.a_criar.insert(codigo, unidade);
        codigo
    }

    fn emitir(&mut self, codigo: u32, escritor: &mut Escritor) {
        if let Some(unidade) = self.a_criar.remove(&codigo) {
            let (marca, bits) = if unidade < 256 { (0, 8) } else { (1, 16) };
            escritor.bits(marca, self.largura);
            escritor.bits(u32::from(unidade), bits);
            self.contar();
        } else {
            escritor.bits(codigo, self.largura);
        }
        self.contar();
    }

    fn contar(&mut self) {
        self.ate_alargar -= 1;
        if self.ate_alargar == 0 {
            self.ate_alargar = 1u64 << self.largura;
            self.largura += 1;
        }
    }
}

/// O alfabeto do `compressToBase64`: o do base64 comum, mas cada letra vale seis bits do fluxo
/// do LZ-String (por isso o crate `base64` não serve aqui).
const ALFABETO: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Letra ASCII → valor (0 a 63); `INVALIDO` para o que não é do alfabeto.
const INVALIDO: u8 = 0xFF;
const VALOR_DA_LETRA: [u8; 128] = {
    let mut tabela = [INVALIDO; 128];
    let mut valor = 0;
    while valor < 64 {
        tabela[ALFABETO[valor] as usize] = valor as u8;
        valor += 1;
    }
    tabela
};

/// Tira o espaço em branco e o `=` de enchimento do fim e troca cada letra pelo seu valor (0 a 63).
fn valores_do_alfabeto(entrada: &str) -> Result<Vec<u8>, ErroDesenho> {
    let mut valores = Vec::with_capacity(entrada.len());
    let mut enchimento = false;
    for caractere in entrada.chars().filter(|c| !c.is_whitespace()) {
        if caractere == '=' {
            enchimento = true;
            continue;
        }
        // Depois do primeiro `=` só pode vir mais `=`.
        if enchimento || !caractere.is_ascii() {
            return Err(ErroDesenho::ComprimidoInvalido);
        }
        match VALOR_DA_LETRA[caractere as usize] {
            INVALIDO => return Err(ErroDesenho::ComprimidoInvalido),
            valor => valores.push(valor),
        }
    }
    Ok(valores)
}

/// Lê os bits do fluxo: seis por letra, do mais forte para o mais fraco; cada código sai com o
/// primeiro bit lido no lugar do menos significativo. Faltar bit é fluxo truncado.
struct Bits<'a> {
    valores: &'a [u8],
    proxima_letra: usize,
    atual: u8,
    restantes: u8,
}

impl<'a> Bits<'a> {
    fn novo(valores: &'a [u8]) -> Self {
        Bits {
            valores,
            proxima_letra: 0,
            atual: 0,
            restantes: 0,
        }
    }

    fn bit(&mut self) -> Result<u32, ErroDesenho> {
        if self.restantes == 0 {
            self.atual = *self
                .valores
                .get(self.proxima_letra)
                .ok_or(ErroDesenho::ComprimidoInvalido)?;
            self.proxima_letra += 1;
            self.restantes = 6;
        }
        self.restantes -= 1;
        Ok(u32::from((self.atual >> self.restantes) & 1))
    }

    fn bits(&mut self, quantos: u32) -> Result<u32, ErroDesenho> {
        let mut codigo = 0;
        for posicao in 0..quantos {
            codigo |= self.bit()? << posicao;
        }
        Ok(codigo)
    }
}

/// O núcleo do `_decompress` do LZ-String, sobre unidades UTF-16.
///
/// Cada entrada do dicionário é sempre um pedaço contíguo do próprio texto de saída (a entrada
/// nova é a anterior mais a primeira letra da atual, e as duas acabaram de ser escritas em
/// seguida). Então o dicionário guarda só (começo, tamanho) e a memória fica limitada pelo
/// tamanho da saída, mesmo num fluxo malicioso.
fn descomprimir_unidades(
    valores: &[u8],
    largura_max: u32,
    unidades_max: usize,
) -> Result<Vec<u16>, ErroDesenho> {
    // Começo e tamanho cabem em `u32`: o limite de saída nunca passa disso.
    let unidades_max = unidades_max.min(u32::MAX as usize);
    let mut bits = Bits::novo(valores);
    let mut saida: Vec<u16> = Vec::new();
    // Os códigos 0, 1 e 2 são "literal de 8 bits", "literal de 16 bits" e "fim": nunca são
    // entradas. O primeiro caractere vira a entrada de número 3.
    let mut dicionario: Vec<(u32, u32)> = vec![(0, 0); 3];

    let primeiro = match bits.bits(2)? {
        0 => bits.bits(8)?,
        1 => bits.bits(16)?,
        2 => return Ok(saida),
        _ => return Err(ErroDesenho::ComprimidoInvalido),
    };
    saida.push(primeiro as u16);
    dicionario.push((0, 1));
    // Onde a entrada anterior foi escrita na saída: (começo, tamanho).
    let mut anterior = (0usize, 1usize);

    let mut largura: u32 = 3;
    let mut ate_alargar: u64 = 4;
    loop {
        let codigo = bits.bits(largura)?;
        let entrada = match codigo {
            0 | 1 => {
                let unidade = bits.bits(if codigo == 0 { 8 } else { 16 })? as u16;
                if saida.len() >= unidades_max {
                    return Err(ErroDesenho::Grande);
                }
                let entrada = (saida.len(), 1);
                saida.push(unidade);
                dicionario.push((entrada.0 as u32, 1));
                ate_alargar -= 1;
                alargar_se_preciso(&mut ate_alargar, &mut largura, largura_max)?;
                entrada
            }
            2 => return Ok(saida),
            _ => {
                let codigo = codigo as usize;
                let novo_inicio = saida.len();
                if let Some(&(inicio, tamanho)) = dicionario.get(codigo) {
                    let (inicio, tamanho) = (inicio as usize, tamanho as usize);
                    reservar(&saida, tamanho, unidades_max)?;
                    saida.extend_from_within(inicio..inicio + tamanho);
                    (novo_inicio, tamanho)
                } else if codigo == dicionario.len() {
                    // O código que acabou de nascer: a anterior mais a primeira letra dela.
                    reservar(&saida, anterior.1 + 1, unidades_max)?;
                    saida.extend_from_within(anterior.0..anterior.0 + anterior.1);
                    saida.push(saida[anterior.0]);
                    (novo_inicio, anterior.1 + 1)
                } else {
                    return Err(ErroDesenho::ComprimidoInvalido);
                }
            }
        };
        // Entrada nova do dicionário: a anterior mais a primeira letra desta, que vem logo depois
        // dela na saída.
        dicionario.push((anterior.0 as u32, anterior.1 as u32 + 1));
        ate_alargar -= 1;
        alargar_se_preciso(&mut ate_alargar, &mut largura, largura_max)?;
        anterior = entrada;
    }
}

fn reservar(saida: &[u16], a_mais: usize, unidades_max: usize) -> Result<(), ErroDesenho> {
    if saida.len().saturating_add(a_mais) > unidades_max {
        Err(ErroDesenho::Grande)
    } else {
        Ok(())
    }
}

/// Quando o dicionário enche o espaço do código atual, o código ganha um bit.
fn alargar_se_preciso(
    ate_alargar: &mut u64,
    largura: &mut u32,
    largura_max: u32,
) -> Result<(), ErroDesenho> {
    if *ate_alargar == 0 {
        *ate_alargar = 1u64 << *largura;
        *largura += 1;
        if *largura > largura_max {
            return Err(ErroDesenho::ComprimidoInvalido);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Vetores gerados com o `lz-string` 1.5.0 do npm (MIT; https://github.com/pieroxy/lz-string),
    // a mesma biblioteca do plugin do Obsidian, com `LZString.compressToBase64(texto)` no Node.
    // O pacote foi instalado numa pasta temporária fora do repositório.
    const OLA: (&str, &str) = ("Hello World", "BIUwNmD2AEDqkCcwBMg=");
    const PTBR: (&str, &str) = (
        "Ação, coração, pão de açúcar: ÀÉÎÕÜ — “aspas” e ñ",
        "IIc4xw9gNABAxhATgQ3NGAHSMAmBTGVAL7mUQC4YABgSYDmBVgHZkBQCGQHAJkBnDHwXAIYBAI9A",
    );
    const EMOJI: (&str, &str) = (
        "Compras 😀 da semana 🛒 ok",
        "MIewtgDgTghgzgAkLwbgAPYQExguBTMMA7LJQJb2EQBrIA==",
    );
    const JSON_PEQUENO: &str = "{\"type\":\"excalidraw\",\"version\":2,\"source\":\"rustidian\",\"elements\":[{\"id\":\"Bx81kLmZ\",\"type\":\"text\",\"text\":\"Olá, mundo 😀\",\"x\":0,\"y\":0}],\"appState\":{},\"files\":{}}";
    const JSON_PEQUENO_B64: &str = "N4IgLgngDgpiBcIYA8DGBDANgSwCYCd0B3EAGhADcZ8BnbAewDsEAmcm+gV31TkX040webOmbkYmGAFsYjMDQQBtUHgQgAQsgAcARgDWAGWkAtMuGh9wKMObA31AeUwBD0gAJpnRrnrvAvBuAAHvmyAgADOQQ4QC+ALrk6FBQAMpg6PYIwNHkAGbYUorwWdFAA==";
    /// 300 letras "a": o dicionário cresce até virar código de 5 bits ou mais.
    const TRES_CENTOS_A: &str = "IY18ZXTt/DFOS1b0c1oA";
    /// 1292 caracteres de um gerador congruencial (ver `texto_longo`): passa por vários tamanhos
    /// de código e usa os literais de 8 bits.
    const LONGO_B64: &str = "LYUwHgxghgNglgEwE5QO4AIAkA5AvAbQAcAKALnGnmTXQDIAZAQgHUBOATQHELZEUMA9AH0hUAGYBlcpF7UMAFwDEARgCsEAOTseVfugCOAOwC0+gMKqhOvjQDsAC2IBrACIAGAPbW56AEIA3AFEAeTgAKwAxbz0AVXkAKQAJMzAAI2iaVV8AaQA6ACJ6fIyMAGcwGABFWgAWbRldGhqwuDdfF2wS9AA2KABqDQBdYgADLr7KgD5/VQA1Uq6xbMD80gBPVC7u1BcRzgkAPS79UgB+AAFfMIAOLoAeSaE+g9VNhpsMboAVZVOPVOklA+6DcMQAGqkIGDuO8fGgAFoxACkg2KsL0qg8AHMBABZLFWdE0VicDzySYIBZEjAAJVQ7DWqmYay6LkIYEUACZsF5qegEAAqGCKGKEWxdACShhquI8XwAzF0wi5JmYBX07l0RqQoDU+hJOV0wGAADS2KAjI58sG+eT0yqDLowc6VGmBZiELry/y0ACUSLWTidWNY1zCa3SfIAgndjMxSgAFGFAnzEX3BVCza5fLqKVDXBCcUpmLoCACuIAkUGU5y6Qk5Rc4a15Kb08SEiglGixAB0jawvibCE4TV1ffQEHd8KlTl0wbgkcxcHdHXy7spJk44AL6Eb2N0kLkELO+b7jEJfQJmLc+fQNN0DhBEiy+YwoOxcM0S2vmacwBK3DrTkBFKCJZloY4hATJx4TEXwukCGoxATdgaiRLpEjgehcW6Fx6lbTJjCxYIoBcAQuigQZGFOTAoAAbi6Qx4iQQgowidC+RAWZiH0L5mD6DD5VYVJslUNECIwDBiGCMRGH0Mc3GICUoDMXAvWCFx73sMY+WCARgkGbATQ4iT0HwYJ8D6VRJijLpBgTeEywlThDT5EY4ECZQYHYQFZD0ARBn8GBWHQZM/JoDxVG6REnEwLplBASZVECGkai6GIDg0XBZgVLp8kmEY+nobN0s5X15E4bJNT5OB5CRMxbCQWtOJiIA=";

    /// O mesmo gerador do Node que produziu `LONGO_B64`.
    fn texto_longo() -> String {
        let mut s = String::new();
        let mut x: u64 = 12345;
        for i in 0..500u32 {
            x = (x * 1_664_525 + 1_013_904_223) % 4_294_967_296;
            s.push(char::from_u32(32 + ((x >> 16) % 90) as u32).unwrap());
            if i % 7 == 0 {
                s.push_str("excalidraw ");
            }
        }
        s
    }

    #[test]
    fn lz_descomprime_amostra_de_referencia() {
        assert_eq!(descomprimir_base64(OLA.1).unwrap(), OLA.0);
        assert_eq!(descomprimir_base64(PTBR.1).unwrap(), PTBR.0);
        assert_eq!(descomprimir_base64(EMOJI.1).unwrap(), EMOJI.0);
        assert_eq!(descomprimir_base64(JSON_PEQUENO_B64).unwrap(), JSON_PEQUENO);
        assert_eq!(descomprimir_base64(TRES_CENTOS_A).unwrap(), "a".repeat(300));
        let longo = texto_longo();
        assert_eq!(longo.chars().count(), 1292);
        assert_eq!(descomprimir_base64(LONGO_B64).unwrap(), longo);
    }

    /// Os pares entrada/saída que a `lz-string` 1.5.0 do npm produziu
    /// (`scripts/excalidraw/gerar-amostras-lz.mjs`): referência independente do nosso código.
    fn referencia() -> Vec<(String, String, String)> {
        let dados: serde_json::Value =
            serde_json::from_str(amostra!("lz-referencia.json")).unwrap();
        dados["amostras"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| {
                let campo = |chave: &str| a[chave].as_str().unwrap().to_owned();
                (campo("nome"), campo("entrada"), campo("saida"))
            })
            .collect()
    }

    #[test]
    fn lz_comprime_igual_a_referencia() {
        let amostras = referencia();
        assert!(amostras.len() >= 10);
        assert!(
            amostras
                .iter()
                .any(|(_, entrada, _)| entrada.len() >= 10 * 1024)
        );
        for (nome, entrada, saida) in &amostras {
            assert_eq!(&comprimir_base64(entrada), saida, "{nome}");
            assert_eq!(&descomprimir_base64(saida).unwrap(), entrada, "{nome}");
        }
        // Os vetores de leitura também são da mesma biblioteca.
        for (texto, b64) in [OLA, PTBR, EMOJI, (JSON_PEQUENO, JSON_PEQUENO_B64)] {
            assert_eq!(comprimir_base64(texto), b64, "{texto:?}");
        }
        assert_eq!(comprimir_base64(""), "Q===");
        assert_eq!(comprimir_base64(&"a".repeat(300)), TRES_CENTOS_A);
        assert_eq!(comprimir_base64(&texto_longo()), LONGO_B64);
    }

    #[test]
    fn lz_ida_e_volta_com_emoji_e_acentos() {
        for texto in [
            "",
            "a",
            "ção ÀÉÎÕÜ",
            "😀",
            "👨‍👩‍👧‍👦 família 🇧🇷",
            "漢字 한국어",
            "\u{0}\u{ff}\u{100}\u{ffff}",
        ] {
            let comprimido = comprimir_base64(texto);
            assert_eq!(comprimido.len() % 4, 0, "{texto:?}");
            assert_eq!(
                descomprimir_base64(&comprimido).unwrap(),
                texto,
                "{texto:?}"
            );
        }
        // Muitos sorteios, com emoji no meio (pares substitutos).
        let letras: Vec<char> = "abc {}\"\n\té漢😀ÿĀ".chars().collect();
        let mut rng = fastrand::Rng::with_seed(0x1207);
        for _ in 0..200 {
            let texto: String = (0..rng.usize(0..400))
                .map(|_| letras[rng.usize(0..letras.len())])
                .collect();
            let comprimido = comprimir_base64(&texto);
            assert_eq!(
                descomprimir_base64(&comprimido).unwrap(),
                texto,
                "{texto:?}"
            );
        }
    }

    #[test]
    fn lz_aceita_quebras_de_linha_e_cr() {
        // O plugin corta em pedaços de 256 caracteres separados por linha em branco; o CRLF do
        // Windows e os espaços perdidos por editores também passam.
        let pedacos: Vec<&str> = LONGO_B64
            .as_bytes()
            .chunks(256)
            .map(|p| std::str::from_utf8(p).unwrap())
            .collect();
        let lf = pedacos.join("\n\n");
        let crlf = pedacos.join("\r\n\r\n");
        let misto = pedacos.join(" \t\r\n \n");
        let esperado = texto_longo();
        assert_eq!(descomprimir_base64(&lf).unwrap(), esperado);
        assert_eq!(descomprimir_base64(&crlf).unwrap(), esperado);
        assert_eq!(descomprimir_base64(&misto).unwrap(), esperado);
        assert_eq!(
            descomprimir_base64(&format!("\n{LONGO_B64}\r\n")).unwrap(),
            esperado
        );
    }

    #[test]
    fn lz_recusa_alfabeto_invalido() {
        for ruim in [
            "AB$D",
            "ab-_",
            "BIUw*mD2",
            "BIUwNmD2AEDq\u{e7}cwBMg=",
            "BIUw=NmD2AEDqkCcwBMg=",
        ] {
            assert_eq!(
                descomprimir_base64(ruim),
                Err(ErroDesenho::ComprimidoInvalido),
                "{ruim:?}"
            );
        }
    }

    #[test]
    fn lz_recusa_fluxo_truncado() {
        assert_eq!(
            descomprimir_base64(&LONGO_B64[..LONGO_B64.len() / 2]),
            Err(ErroDesenho::ComprimidoInvalido)
        );
        assert_eq!(
            descomprimir_base64(&JSON_PEQUENO_B64[..JSON_PEQUENO_B64.len() - 8]),
            Err(ErroDesenho::ComprimidoInvalido)
        );
        // Só uma letra: faltam bits até para o primeiro caractere.
        assert_eq!(
            descomprimir_base64("B"),
            Err(ErroDesenho::ComprimidoInvalido)
        );
        // O tipo de literal "3" não existe.
        assert_eq!(
            descomprimir_base64("wAAA"),
            Err(ErroDesenho::ComprimidoInvalido)
        );
    }

    #[test]
    fn lz_vazio_vira_texto_vazio() {
        assert_eq!(descomprimir_base64("").unwrap(), "");
        assert_eq!(descomprimir_base64(" \n\r\n").unwrap(), "");
        // `compressToBase64("")` do JavaScript.
        assert_eq!(descomprimir_base64("Q===").unwrap(), "");
    }

    #[test]
    fn lz_par_substituto_sozinho_vira_erro() {
        // "\ud83d" e "ab\ude00cd" no JavaScript: metade de um par substituto.
        assert_eq!(descomprimir_base64("rwbQ"), Err(ErroDesenho::TextoInvalido));
        assert_eq!(
            descomprimir_base64("IYI0AHsMYCZA"),
            Err(ErroDesenho::TextoInvalido)
        );
    }

    #[test]
    fn lz_limita_largura_de_codigo_e_tamanho() {
        // O limite de 24 bits é o de produção; com limites pequenos os mesmos vetores estouram.
        assert_eq!(
            descomprimir_base64_com_limites(LONGO_B64, 5, LIMITE_DESCOMPRIMIDO),
            Err(ErroDesenho::ComprimidoInvalido)
        );
        assert_eq!(
            descomprimir_base64_com_limites(TRES_CENTOS_A, LIMITE_LARGURA_CODIGO, 100),
            Err(ErroDesenho::Grande)
        );
        assert_eq!(
            descomprimir_base64_com_limites(TRES_CENTOS_A, LIMITE_LARGURA_CODIGO, 300).unwrap(),
            "a".repeat(300)
        );
    }

    #[test]
    fn lz_repeticao_enorme_para_no_limite_sem_gastar_memoria() {
        // 396 letras viram 50 mil "a" (`"a".repeat(50000)` no JavaScript). Com o limite baixo o
        // fluxo para antes de escrever tudo.
        const CINQUENTA_MIL_A: &str = "IY18ZXTt/DFOS1b0c17Pd/wYUcSaWeRZVdTbXfQ408y62+x519z73/wMFDhI0WPETJU6TNlz5CxUuUrVa9Rs1btO3Xv0HDR4ydNnzFy1es3bd+w8dPnL12/cfPX7z99//AYFBwSGhYeERkVHRMbFx8QmJSckpqWnpGZlZ2Tm5efkFhUXFJaVl5RWVVdU1tXX1DY1NzS2tbe0dnV3dPb19/QODQ8Mjo2PjE5NT0zOzc/MLi0vLK6tr6xubW9s7u3v7B4dHxyenZ+cXl1fXN7d39w+PT88vr2/vH59f3z+/f/8AwFA4Eg0Fg8EQyFQ6Ew2Fw+EIxFI5Eo1Fo9EYzFY7E43F4/EEwlE4kk0lk8kUylU6k02l0+kMxlM5ks1ls9kczlc7k83kXIA";
        assert_eq!(
            descomprimir_base64(CINQUENTA_MIL_A).unwrap(),
            "a".repeat(50_000)
        );
        assert_eq!(
            descomprimir_base64_com_limites(CINQUENTA_MIL_A, LIMITE_LARGURA_CODIGO, 10_000),
            Err(ErroDesenho::Grande)
        );
    }

    #[test]
    fn lz_lixo_aleatorio_nunca_da_panico() {
        // Fluxos de bits sem nenhum sentido, de várias larguras: tem de dar erro (ou, por
        // acaso, um texto), nunca `panic` nem memória sem fim.
        let alfabeto = ALFABETO;
        let mut x: u64 = 7;
        for tamanho in 1..400usize {
            let mut entrada = String::new();
            for _ in 0..tamanho {
                x = x
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                entrada.push(alfabeto[(x >> 58) as usize] as char);
            }
            let _ = descomprimir_base64_com_limites(&entrada, LIMITE_LARGURA_CODIGO, 100_000);
        }
        // E o fluxo válido com um byte trocado.
        for posicao in (0..LONGO_B64.len()).step_by(7) {
            let mut bytes = LONGO_B64.as_bytes().to_vec();
            bytes[posicao] = if bytes[posicao] == b'A' { b'B' } else { b'A' };
            let entrada = String::from_utf8(bytes).unwrap();
            let _ = descomprimir_base64_com_limites(&entrada, LIMITE_LARGURA_CODIGO, 100_000);
        }
    }

    #[test]
    fn lz_texto_acentuado_e_emoji_voltam_inteiros() {
        let emoji = descomprimir_base64(EMOJI.1).unwrap();
        assert!(emoji.contains('😀') && emoji.contains('🛒'));
        let ptbr = descomprimir_base64(PTBR.1).unwrap();
        assert!(ptbr.contains("Ação") && ptbr.contains('“'));
    }
}
