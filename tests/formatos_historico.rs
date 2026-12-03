//! Trava de formato do histórico (`<cofre>/.rustidian/historico.redb`).
//!
//! O app novo precisa abrir o histórico que o app antigo gravou: a atualização automática troca o
//! programa, mas não o arquivo do usuário. Aqui, uma fixture binária gravada pelo código de quando
//! o formato 1 nasceu (`tests/fixtures/formatos/historico-f1.redb`) é aberta (sempre uma CÓPIA) e o
//! conteúdo é conferido byte a byte. Se um dia este teste quebrar, o formato mudou sem querer.
//!
//! # Subindo o formato de propósito
//!
//! 1. Sobe `FORMATO` em `crates/nota-historico/src/historico.rs` e escreve a migração.
//! 2. **Não apaga nem regera** `historico-f1.redb`: ela continua provando que o formato 1 abre.
//! 3. Roda `cargo test --test formatos_historico -- --ignored regerar` para criar
//!    `historico-f2.redb` (o teste recusa sobrescrever uma fixture que já existe) e acrescenta um
//!    teste `abre_a_fixture_f2` ao lado de `abre_a_fixture_f1`, no mesmo molde.
//!
//! A CI roda este arquivo em `cargo test --all-targets` e em `--no-default-features --tests`.

use nota_historico::{FORMATO, Historico, NotaId, Origem, Registrado, VersaoId};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const T0: u64 = 1_700_000_000;
const VERSOES_DA_LONGA: u64 = 140;

fn em(segundos: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(segundos)
}

fn nota(n: &str) -> NotaId {
    NotaId::novo(n)
}

fn fixture(formato: u8) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/formatos")
        .join(format!("historico-f{formato}.redb"))
}

/// As seis versões de `a.md`: o texto cresce, uma linha é trocada, outra some.
fn texto_de_a(versao: u64) -> String {
    let mut linhas = vec!["# Diário de bordo".to_owned(), String::new()];
    for n in 1..=versao {
        linhas.push(format!("Dia {n}: choveu o dia todo e o café acabou."));
    }
    if versao >= 4 {
        linhas[2] = "Dia 1: CHOVEU o dia todo (corrigido).".to_owned();
    }
    if versao >= 6 {
        linhas.remove(3);
    }
    linhas.join("\n") + "\n"
}

fn origem_de_a(versao: u64) -> Origem {
    match versao {
        4 => Origem::Externa,
        6 => Origem::Sync,
        _ => Origem::Editor,
    }
}

const TEXTOS_DE_B: [&str; 3] = [
    "Lista: pão, leite.\n",
    "Lista: pão, leite, ovos, açaí.\n",
    "Lista: pão, leite, ovos, açaí.\n\nTudo com acentuação: ação, coração, 日本語, ✓.\n",
];

fn texto_da_longa(versao: u64) -> String {
    (0..versao)
        .map(|n| format!("linha {n}: ação ✓ e mais um pouco de texto para comprimir\n"))
        .collect()
}

/// Grava o histórico de teste com o código de hoje. Só o teste ignorado chama.
fn gravar_fixture(caminho: &Path) {
    let mut h = Historico::abrir(caminho).unwrap();
    let a = nota("a.md");
    for v in 1..=6 {
        h.gravar(&a, &texto_de_a(v), em(T0 + v * 60), origem_de_a(v))
            .unwrap()
            .expect("versão nova");
    }
    h.nomear(&a, VersaoId(3), Some("marco 1".into())).unwrap();
    let b = nota("pasta/b.md");
    for (i, t) in TEXTOS_DE_B.iter().enumerate() {
        h.gravar(&b, t, em(T0 + 1_000 + i as u64), Origem::Editor)
            .unwrap();
    }
    let longa = nota("longa.md");
    for v in 1..=VERSOES_DA_LONGA {
        h.gravar(
            &longa,
            &texto_da_longa(v),
            em(T0 + 5_000 + v * 10),
            Origem::Editor,
        )
        .unwrap();
    }
    // Árvore de desfazer de `a.md`: A -> AB -> ABC, Ctrl+Z até AB, e ABD num galho novo.
    h.desfazer_abrir(&a, "A", em(T0 + 100), 100).unwrap();
    let Registrado::Novo(_) = h.desfazer_registrar(&a, "AB", em(T0 + 101)).unwrap() else {
        panic!("AB devia ser passo novo");
    };
    let Registrado::Novo(_) = h.desfazer_registrar(&a, "ABC", em(T0 + 102)).unwrap() else {
        panic!("ABC devia ser passo novo");
    };
    let Registrado::Movido(_) = h.desfazer_registrar(&a, "AB", em(T0 + 103)).unwrap() else {
        panic!("AB devia ser um passo que já existia");
    };
    let Registrado::Novo(_) = h.desfazer_registrar(&a, "ABD", em(T0 + 104)).unwrap() else {
        panic!("ABD devia ser passo novo");
    };
    // Árvore de `pasta/b.md`, depois uma mudança de fora do app: a árvore antiga é arquivada.
    h.desfazer_abrir(&b, "X", em(T0 + 200), 100).unwrap();
    h.desfazer_registrar(&b, "XY", em(T0 + 201)).unwrap();
    let aberta = h
        .desfazer_abrir(&b, "texto mudado por outro programa", em(T0 + 202), 100)
        .unwrap();
    assert!(!aberta.aplicada);
    h.persistir().unwrap();
}

/// Confere tudo o que a fixture guarda. `h` é sempre uma cópia aberta.
fn conferir_conteudo(h: &Historico) {
    h.conferir_referencias().unwrap();
    let mut notas: Vec<String> = h
        .notas()
        .unwrap()
        .iter()
        .map(|n| n.como_str().to_owned())
        .collect();
    notas.sort();
    assert_eq!(notas, ["a.md", "longa.md", "pasta/b.md"]);

    let a = nota("a.md");
    let versoes = h.versoes(&a).unwrap();
    assert_eq!(versoes.len(), 6);
    for (i, info) in versoes.iter().enumerate() {
        let v = i as u64 + 1;
        assert_eq!(info.id, VersaoId(v), "id da versão");
        assert_eq!(info.quando, em(T0 + v * 60), "hora da versão {v}");
        assert_eq!(info.origem, origem_de_a(v), "origem da versão {v}");
        assert_eq!(info.tamanho, texto_de_a(v).len(), "tamanho da versão {v}");
        assert_eq!(
            info.nome.as_deref(),
            (v == 3).then_some("marco 1"),
            "nome da versão {v}"
        );
        assert_eq!(
            h.ler(&a, info.id).unwrap(),
            texto_de_a(v),
            "texto de a.md v{v}"
        );
    }

    let b = nota("pasta/b.md");
    assert_eq!(h.versoes(&b).unwrap().len(), TEXTOS_DE_B.len());
    for (i, t) in TEXTOS_DE_B.iter().enumerate() {
        assert_eq!(h.ler(&b, VersaoId(i as u64 + 1)).unwrap(), *t);
    }

    let longa = nota("longa.md");
    assert_eq!(h.versoes(&longa).unwrap().len() as u64, VERSOES_DA_LONGA);
    for v in [1, 2, 64, 127, 128, 129, VERSOES_DA_LONGA] {
        assert_eq!(
            h.ler(&longa, VersaoId(v)).unwrap(),
            texto_da_longa(v),
            "longa.md v{v}"
        );
    }

    // A árvore de desfazer de a.md: duas pontas (ABC e ABD), a nota está em ABD.
    let galhos = h.desfazer_galhos(&a).unwrap();
    assert_eq!(galhos.passos, 4, "A, AB, ABC e ABD");
    let mut pontas: Vec<(String, bool)> = galhos
        .galhos
        .iter()
        .map(|g| (h.desfazer_texto(&a, g.no).unwrap(), g.atual))
        .collect();
    pontas.sort();
    assert_eq!(
        pontas,
        [("ABC".to_owned(), false), ("ABD".to_owned(), true)]
    );
    assert!(galhos.arquivadas.is_empty());

    // A de b.md: a mudança de fora arquivou a primeira árvore e a nova só tem a raiz.
    let galhos = h.desfazer_galhos(&b).unwrap();
    assert_eq!(galhos.arquivadas.len(), 1);
    assert_eq!(galhos.arquivadas[0].passos, 2);
    assert_eq!(galhos.passos, 1);
}

/// Copia a fixture para uma pasta temporária: o teste nunca abre (nem muda) o arquivo versionado.
fn copia_da_fixture(formato: u8) -> (tempfile::TempDir, PathBuf) {
    let origem = fixture(formato);
    assert!(origem.is_file(), "falta a fixture {}", origem.display());
    let pasta = tempfile::tempdir().unwrap();
    let copia = pasta.path().join("historico.redb");
    std::fs::copy(&origem, &copia).unwrap();
    (pasta, copia)
}

#[test]
fn abre_a_fixture_f1() {
    let original = std::fs::read(fixture(1)).unwrap();
    let (_pasta, copia) = copia_da_fixture(1);
    {
        let h = Historico::abrir(&copia).unwrap();
        conferir_conteudo(&h);
    }
    // Reabrir e gravar por cima do formato antigo continua funcionando, e o que já havia não muda.
    {
        let mut h = Historico::abrir(&copia).unwrap();
        let a = nota("a.md");
        let nova = h
            .gravar(
                &a,
                "texto novo depois da migração\n",
                em(T0 + 9_000),
                Origem::Editor,
            )
            .unwrap()
            .expect("versão nova");
        assert_eq!(nova, VersaoId(7));
        h.persistir().unwrap();
    }
    let h = Historico::abrir(&copia).unwrap();
    let a = nota("a.md");
    assert_eq!(
        h.ler(&a, VersaoId(7)).unwrap(),
        "texto novo depois da migração\n"
    );
    for v in 1..=6 {
        assert_eq!(h.ler(&a, VersaoId(v)).unwrap(), texto_de_a(v));
    }
    h.conferir_referencias().unwrap();
    // O arquivo versionado não foi tocado por nada disto.
    assert_eq!(std::fs::read(fixture(1)).unwrap(), original);
}

/// Subir `FORMATO` sem deixar uma fixture do formato novo ao lado das antigas quebra aqui.
#[test]
fn todo_formato_ate_o_atual_tem_a_sua_fixture() {
    assert!(FORMATO >= 1);
    for f in 1..=FORMATO {
        assert!(
            fixture(f).is_file(),
            "falta tests/fixtures/formatos/historico-f{f}.redb (veja o início de tests/formatos_historico.rs)"
        );
    }
}

/// Cria a fixture do formato atual. Só se roda de propósito: `-- --ignored regerar`.
/// Recusa sobrescrever (apague o arquivo à mão só se tiver certeza de que o formato ainda não saiu
/// em nenhuma versão instalada). Ao subir `FORMATO`, mantenha `historico-f1.redb` como está.
#[test]
#[ignore = "gera a fixture do formato atual; só ao subir FORMATO de propósito"]
fn regerar_a_fixture_do_formato_atual() {
    let destino = fixture(FORMATO);
    assert!(
        !destino.exists(),
        "{} já existe; não se sobrescreve uma fixture de um formato que já circulou",
        destino.display()
    );
    std::fs::create_dir_all(destino.parent().unwrap()).unwrap();
    gravar_fixture(&destino);
}
