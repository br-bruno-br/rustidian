//! Trava dos formatos que cruzam versões do programa: o banco de estado da sincronização
//! (`sync.redb`) e as mensagens JSON do protocolo com o servidor.
//!
//! Por quê: com atualização automática, aparelhos de versões diferentes sincronizam o mesmo
//! cofre e um aparelho pode voltar a uma versão anterior. As fixtures em
//! `tests/fixtures/formatos/` foram gravadas por versões antigas do código e **nunca** são
//! reescritas ao mudar o código; este teste abre uma CÓPIA e confere o conteúdo exato. Se um
//! teste daqui quebrar, o formato mudou de um jeito que versões antigas ou novas não leem:
//! volte atrás, ou faça a mudança de forma aditiva e versionada.

use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nota_cripto::ChaveCofre;
use nota_sync::estado::{Estado, FaseEnvio, Intencao};
use nota_sync::motor::EntradaBase;
use nota_sync::protocolo::{Conflito409, ItemRemoto, Mudancas, PedidoPublicar, RespostaPublicar};
use nota_sync::{Opcoes, RemotoMemoria};
use redb::{Database, TableDefinition};
use rustidian::sync::gate::SaveGate;
use rustidian::sync::runner::{SyncRunner, Timing};
use rustidian::sync::status::Phase;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn pasta_fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/formatos")
}

fn id(c: char) -> String {
    c.to_string().repeat(64)
}

fn hash(n: u8) -> [u8; 32] {
    [n; 32]
}

fn item(c: char, versao: u64, apagado: bool, seq: u64) -> ItemRemoto {
    ItemRemoto {
        id: id(c),
        versao,
        hash_blob: (!apagado).then(|| id((b'a' + (versao as u8)) as char)),
        apagado,
        seq,
    }
}

fn entrada(c: char, versao: u64, caminho: Option<&str>, h: Option<u8>) -> EntradaBase {
    EntradaBase {
        id: id(c),
        caminho: caminho.map(String::from),
        versao,
        hash: h.map(hash),
    }
}

/// O plano gravado no diário: uma intenção de cada tipo (e as duas fases do envio).
fn plano() -> Vec<Intencao> {
    vec![
        Intencao::Enviar {
            id: id('1'),
            caminho: "notas/a.md".into(),
            vbase: 3,
            fase: FaseEnvio::Inicio,
        },
        Intencao::Enviar {
            id: id('2'),
            caminho: "notas/b.md".into(),
            vbase: 0,
            fase: FaseEnvio::Enviado {
                hash_blob: id('b'),
                hash_texto: hash(7),
            },
        },
        Intencao::EnviarLapide {
            id: id('3'),
            caminho: Some("notas/c.md".into()),
            vbase: 2,
        },
        Intencao::EnviarLapide {
            id: id('4'),
            caminho: None,
            vbase: 1,
        },
        Intencao::Baixar {
            id: id('5'),
            caminho: "notas/d.md".into(),
            rv: 4,
            hash_blob: id('c'),
            hash_remoto: hash(9),
            esperado: Some(hash(8)),
        },
        Intencao::ApagarLocal {
            id: id('6'),
            caminho: "notas/e.md".into(),
            rv: Some(5),
            esperado: hash(6),
            sem_copia: false,
        },
        Intencao::GravarConflito {
            caminho: "notas/f.md".into(),
            nome: "notas/f (conflito pc 2026-01-01 1200).md".into(),
            esperado: hash(5),
        },
        Intencao::BaixarComo {
            id: id('7'),
            caminho_remoto: "notas/g.md".into(),
            nome: "notas/g (conflito pc 2026-01-01 1200).md".into(),
            rv: 6,
            hash_blob: id('d'),
            hash_remoto: hash(4),
        },
    ]
}

/// Enche um banco novo com o que o sincronizador grava de verdade: caixa de entrada, base,
/// diário (com um furo, de uma intenção já concluída) e log.
fn preencher(e: &Estado) {
    e.guardar_remoto(
        &[
            item('a', 3, false, 5),
            item('b', 2, true, 6),
            item('c', 1, false, 7),
        ],
        7,
    )
    .unwrap();
    e.gravar_base(
        &entrada('a', 3, Some("notas/a.md"), Some(1)),
        Some(&item('a', 3, false, 5)),
    )
    .unwrap();
    e.gravar_base(&entrada('b', 2, Some("notas/b.md"), None), None)
        .unwrap();
    e.gravar_plano(&plano()).unwrap();
    // A intenção de chave 3 termina: o diário fica com um furo e `diario_prox` continua em 8.
    e.concluir(3, Some(&entrada('4', 1, None, None)), None)
        .unwrap();
    for linha in ["blob do item 1111 ausente", "caminho perigoso", "terceira"] {
        e.registrar(linha).unwrap();
    }
}

/// Confere, por inteiro, o que `preencher` gravou.
fn conferir(e: &Estado) {
    assert_eq!(e.seq().unwrap(), 7);

    let remotos = e.remotos().unwrap();
    assert_eq!(remotos.len(), 3);
    assert_eq!(remotos[&id('a')], item('a', 3, false, 5));
    assert_eq!(remotos[&id('b')], item('b', 2, true, 6));
    assert_eq!(remotos[&id('b')].hash_blob, None);
    assert_eq!(remotos[&id('c')], item('c', 1, false, 7));

    let base = e.base().unwrap();
    assert_eq!(base.len(), 3);
    assert_eq!(base[&id('a')], entrada('a', 3, Some("notas/a.md"), Some(1)));
    assert_eq!(base[&id('b')], entrada('b', 2, Some("notas/b.md"), None));
    assert_eq!(base[&id('4')], entrada('4', 1, None, None));

    let diario = e.diario().unwrap();
    let esperado: Vec<(u64, Intencao)> = plano()
        .into_iter()
        .enumerate()
        .filter(|(k, _)| *k != 3)
        .map(|(k, i)| (k as u64, i))
        .collect();
    assert_eq!(diario, esperado);

    assert_eq!(
        e.log().unwrap(),
        ["blob do item 1111 ausente", "caminho perigoso", "terceira"]
    );
}

/// Depois de abrir, o banco antigo tem de continuar a numerar de onde parou.
fn conferir_contadores(e: &Estado) {
    e.gravar_plano(&[Intencao::EnviarLapide {
        id: id('9'),
        caminho: None,
        vbase: 0,
    }])
    .unwrap();
    assert_eq!(e.diario().unwrap().last().unwrap().0, 8);
    e.registrar("quarta").unwrap();
    assert_eq!(e.log().unwrap().last().unwrap(), "quarta");
    assert_eq!(e.log().unwrap().len(), 4);
}

fn copia_da_fixture(nome: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let destino = dir.path().join("sync.redb");
    std::fs::copy(pasta_fixtures().join(nome), &destino)
        .unwrap_or_else(|e| panic!("fixture {nome} ausente: {e}"));
    (dir, destino)
}

/// `sync-f1.redb`: gravado pelo código ANTES de existir a marca `formato` (o `sync.redb` que
/// os aparelhos já têm). Congelado: não é regerado.
#[test]
fn estado_f1_sem_marca_abre_e_mantem_tudo() {
    let (_dir, arq) = copia_da_fixture("sync-f1.redb");
    let e = Estado::abrir(&arq).unwrap();
    conferir(&e);
    conferir_contadores(&e);
}

/// `sync-f1-marcado.redb`: o formato 1 já com a marca `formato = 1` no `meta`.
#[test]
fn estado_f1_marcado_abre_e_mantem_tudo() {
    let (_dir, arq) = copia_da_fixture("sync-f1-marcado.redb");
    let e = Estado::abrir(&arq).unwrap();
    conferir(&e);
    conferir_contadores(&e);
    // Abrir de novo (como o próximo ciclo) segue igual.
    drop(e);
    let e = Estado::abrir(&arq).unwrap();
    assert_eq!(e.log().unwrap().len(), 4);
}

// ------------------------------------------------ estado de uma versão mais nova (no app)

/// Grava `formato = 99` no `meta` como uma versão futura faria. Os nomes da tabela e da chave
/// fazem parte do contrato do arquivo: se mudarem, versões antigas não acham a marca.
fn gravar_formato_futuro(arquivo: &Path) {
    const META: TableDefinition<&str, u64> = TableDefinition::new("meta");
    let db = Database::create(arquivo).unwrap();
    let w = db.begin_write().unwrap();
    {
        let mut m = w.open_table(META).unwrap();
        m.insert("formato", 99).unwrap();
    }
    w.commit().unwrap();
}

/// O que o app (e o `nota servico`, que usa o mesmo `SyncRunner`) faz quando o `sync.redb` é de
/// uma versão mais nova: a sincronização para com um aviso, e o banco e o cofre ficam como estão.
/// Nada de apagar nem recriar o estado (isso faria o aparelho ressincronizar tudo do zero).
#[test]
fn app_com_estado_de_versao_mais_nova_para_com_aviso_e_nao_mexe_em_nada() {
    let cofre = tempfile::tempdir().unwrap();
    std::fs::write(cofre.path().join("nota.md"), "minha nota").unwrap();
    let estado = tempfile::tempdir().unwrap();
    let arquivo = estado.path().join("sync.redb");
    {
        // O estado de antes (com dados) e depois a marca de uma versão futura.
        let e = Estado::abrir(&arquivo).unwrap();
        preencher(&e);
    }
    gravar_formato_futuro(&arquivo);
    let antes = std::fs::read(&arquivo).unwrap();

    let runner = SyncRunner::start(
        Opcoes {
            cofre: cofre.path().to_path_buf(),
            estado: arquivo.clone(),
            aparelho: "pc".into(),
        },
        ChaveCofre::nova(),
        RemotoMemoria::novo(),
        Arc::new(SaveGate::default()),
        Timing::default(),
        || {},
    );
    let limite = Instant::now() + Duration::from_secs(20);
    let status = loop {
        let s = runner.status();
        if s.phase == Phase::Failed || Instant::now() > limite {
            break s;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    runner.stop(Duration::from_secs(5));

    assert_eq!(status.phase, Phase::Failed);
    let erro = status.error.expect("a tela precisa do motivo");
    assert!(
        erro.contains(
            "o estado da sincronização foi gravado por uma versão mais nova do Rustidian (formato 99); atualize o programa"
        ),
        "{erro}"
    );
    assert!(
        std::fs::read(&arquivo).unwrap() == antes,
        "sync.redb intacto"
    );
    assert_eq!(
        std::fs::read_to_string(cofre.path().join("nota.md")).unwrap(),
        "minha nota"
    );
}

// ---------------------------------------------------------------- protocolo (JSON no fio)

fn pasta_protocolo() -> PathBuf {
    pasta_fixtures().join("protocolo-v1")
}

/// Cada mensagem do protocolo v1 com o valor que a fixture tem de conter, por nome de arquivo.
/// O servidor e os clientes de versões diferentes trocam exatamente estes JSONs.
fn mensagens() -> Vec<(&'static str, Box<dyn Mensagem>)> {
    vec![
        ("item-remoto.json", Box::new(item('a', 3, false, 5))),
        ("item-remoto-lapide.json", Box::new(item('b', 2, true, 6))),
        (
            "mudancas.json",
            Box::new(Mudancas {
                itens: vec![item('a', 3, false, 5), item('b', 2, true, 6)],
                seq: 6,
                mais: true,
            }),
        ),
        (
            "pedido-publicar.json",
            Box::new(PedidoPublicar {
                versao_base: 3,
                hash_blob: Some(id('c')),
                apagado: false,
            }),
        ),
        (
            "pedido-publicar-lapide.json",
            Box::new(PedidoPublicar {
                versao_base: 4,
                hash_blob: None,
                apagado: true,
            }),
        ),
        (
            "resposta-publicar.json",
            Box::new(RespostaPublicar { versao: 4, seq: 9 }),
        ),
        (
            "conflito-409.json",
            Box::new(Conflito409 {
                versao_atual: 5,
                hash_blob: Some(id('d')),
                apagado: false,
            }),
        ),
        (
            "conflito-409-lapide.json",
            Box::new(Conflito409 {
                versao_atual: 6,
                hash_blob: None,
                apagado: true,
            }),
        ),
    ]
}

/// Uma mensagem do protocolo, sem o tipo: o que o teste precisa de cada uma.
trait Mensagem {
    /// O JSON que o código de hoje escreve para este valor.
    fn escrever(&self) -> Value;
    /// Lê `v` como o tipo da mensagem e confere que é igual ao valor esperado.
    fn conferir_leitura(&self, v: &Value) -> Value;
}

impl<T: Serialize + DeserializeOwned + PartialEq + Debug> Mensagem for T {
    fn escrever(&self) -> Value {
        serde_json::to_value(self).unwrap()
    }

    fn conferir_leitura(&self, v: &Value) -> Value {
        let lido: T =
            serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("não lê {v}: {e}"));
        assert_eq!(&lido, self, "lido de {v}");
        serde_json::to_value(&lido).unwrap()
    }
}

fn ler_fixture(nome: &str) -> Value {
    let caminho = pasta_protocolo().join(nome);
    let texto = std::fs::read_to_string(&caminho)
        .unwrap_or_else(|e| panic!("fixture {} ausente: {e}", caminho.display()));
    serde_json::from_str(&texto).unwrap()
}

/// Acrescenta um campo desconhecido em todo objeto do JSON (como faria uma versão mais nova).
fn com_campo_extra(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut novo = serde_json::Map::new();
            for (k, x) in m {
                novo.insert(k.clone(), com_campo_extra(x));
            }
            novo.insert(
                "campo_de_versao_futura".into(),
                json!({"qualquer": [1, 2, 3]}),
            );
            Value::Object(novo)
        }
        Value::Array(a) => Value::Array(a.iter().map(com_campo_extra).collect()),
        outro => outro.clone(),
    }
}

/// Todo campo de `antigo` existe em `novo` (recursivamente), com o mesmo valor escalar.
fn nada_sumiu(antigo: &Value, novo: &Value, onde: &str) {
    match (antigo, novo) {
        (Value::Object(a), Value::Object(n)) => {
            for (k, x) in a {
                let y = n
                    .get(k)
                    .unwrap_or_else(|| panic!("o campo `{onde}.{k}` sumiu ao reescrever"));
                nada_sumiu(x, y, &format!("{onde}.{k}"));
            }
        }
        (Value::Array(a), Value::Array(n)) => {
            assert_eq!(a.len(), n.len(), "tamanho de `{onde}` mudou");
            for (i, (x, y)) in a.iter().zip(n).enumerate() {
                nada_sumiu(x, y, &format!("{onde}[{i}]"));
            }
        }
        (a, n) => assert_eq!(a, n, "o valor de `{onde}` mudou"),
    }
}

#[test]
fn protocolo_v1_le_cada_fixture() {
    for (nome, esperado) in mensagens() {
        let fixture = ler_fixture(nome);
        esperado.conferir_leitura(&fixture);
    }
}

#[test]
fn protocolo_v1_ignora_campo_desconhecido_de_versao_mais_nova() {
    for (nome, esperado) in mensagens() {
        let futuro = com_campo_extra(&ler_fixture(nome));
        assert_ne!(futuro, ler_fixture(nome));
        esperado.conferir_leitura(&futuro);
    }
}

#[test]
fn protocolo_v1_reescrito_nao_perde_campo() {
    for (nome, esperado) in mensagens() {
        let fixture = ler_fixture(nome);
        let reescrito = esperado.conferir_leitura(&fixture);
        nada_sumiu(&fixture, &reescrito, nome);
        // E o que o código escreve hoje é, campo a campo, o que a fixture guarda.
        nada_sumiu(&fixture, &esperado.escrever(), nome);
        nada_sumiu(&esperado.escrever(), &fixture, nome);
    }
}

#[test]
fn protocolo_v1_mensagem_sem_campo_obrigatorio_nao_e_aceita() {
    // O contrário da tolerância: um campo que existe hoje e sumisse numa versão futura
    // quebraria quem ainda lê o formato atual. Esta trava lembra de acrescentar sempre,
    // nunca tirar (e de dar `#[serde(default)]` ao que for novo).
    let mut v = ler_fixture("pedido-publicar.json");
    v.as_object_mut().unwrap().remove("versao_base");
    assert!(serde_json::from_value::<PedidoPublicar>(v).is_err());
}

// ------------------------------------------------------------- regerar (de propósito)

/// **Só rode ao mudar o formato DE PROPÓSITO**, e depois de decidir como as versões antigas vão
/// continuar lendo (mudança aditiva, ou `FORMATO_ESTADO` novo com migração). Regera:
/// - `sync-f1-marcado.redb` (estado com a marca `formato`), e
/// - `protocolo-v1/*.json`.
///
/// Nunca apague nem sobrescreva as fixtures antigas ao criar um formato novo: acrescente
/// `sync-f2.redb`, `protocolo-v2/` etc. e mantenha os testes que leem as antigas. `sync-f1.redb`
/// (gravado antes da marca existir) não pode ser regerado com o código de hoje.
///
/// `cargo test --test formatos_sync -- --ignored regerar_fixtures`
#[test]
#[ignore = "so para regerar as fixtures, de proposito"]
fn regerar_fixtures() {
    let estado = pasta_fixtures().join("sync-f1-marcado.redb");
    let _ = std::fs::remove_file(&estado);
    preencher(&Estado::abrir(&estado).unwrap());

    std::fs::create_dir_all(pasta_protocolo()).unwrap();
    for (nome, mensagem) in mensagens() {
        let mut texto = serde_json::to_string_pretty(&mensagem.escrever()).unwrap();
        texto.push('\n');
        std::fs::write(pasta_protocolo().join(nome), texto).unwrap();
    }
}
