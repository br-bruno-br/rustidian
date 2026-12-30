//! Onde fica a pasta do cofre.
//!
//! No Android é a pasta do app na área compartilhada, `Android/data/<pacote>/files/Cofre`
//! (a que o gerenciador de arquivos e o Syncthing alcançam, sem pedir permissão de
//! armazenamento amplo). Se o Android não deixar criar lá, cai na pasta interna do app e a
//! tela avisa, para o dono saber que as notas não estão na pasta compartilhada.
//!
//! Onde já há notas vale mais que essa preferência (ver `escolher`): a pasta compartilhada pode
//! passar a existir depois, e trocar para ela vazia esconderia as notas. Nada é movido, copiado
//! nem apagado aqui.
//!
//! O controle da sincronização fica fora do cofre e vale para **uma** pasta, com notas: se o cofre
//! mudar de pasta ou aparecer sem nota nenhuma, `amarrar_estado` o descarta antes de qualquer ciclo.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use nota_sync::caminhos::{eh_temporario, eh_temporario_do_app};
use nota_sync::cofre as disco;

use super::ajustes::Arquivos;

/// Identificador do app (`Dioxus.toml`).
pub const PACOTE: &str = "dev.rustidian.app";

/// Onde o cofre ficou e, se precisou usar a reserva, o motivo em português.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Local {
    pub raiz: PathBuf,
    pub aviso: Option<String>,
}

/// Caminhos possíveis da pasta externa do app, do mais certo ao menos certo.
pub fn candidatos_externos(pacote: &str, armazenamento: Option<&str>) -> Vec<PathBuf> {
    let mut v = vec![base_externa("/storage/emulated/0", pacote)];
    if let Some(a) = armazenamento.filter(|a| !a.is_empty()) {
        let c = base_externa(a, pacote);
        if !v.contains(&c) {
            v.push(c);
        }
    }
    v
}

fn base_externa(raiz: &str, pacote: &str) -> PathBuf {
    Path::new(raiz.trim_end_matches('/'))
        .join("Android")
        .join("data")
        .join(pacote)
        .join("files")
        .join("Cofre")
}

/// Pasta interna do app (só ele enxerga), usada se a externa falhar.
pub fn reserva_interna(pacote: &str) -> PathBuf {
    PathBuf::from(format!("/data/data/{pacote}/files/Cofre"))
}

/// Onde ficam a configuração e o estado da sincronização: a pasta **interna** do app
/// (`/data/data/<pacote>/files/sync`), que só o app enxerga e que o gerenciador de arquivos e o
/// Syncthing não alcançam. Fora do Android (testes e prints): `RUSTIDIAN_ESTADO` ou uma pasta
/// temporária.
pub fn pasta_de_estado() -> PathBuf {
    if cfg!(target_os = "android") {
        PathBuf::from(format!("/data/data/{PACOTE}/files/sync"))
    } else {
        std::env::var_os("RUSTIDIAN_ESTADO")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("rustidian-android-estado"))
    }
}

/// A pasta existe (ou foi criada) e o app consegue gravar nela?
pub fn utilizavel(pasta: &Path) -> bool {
    if fs::create_dir_all(pasta).is_err() {
        return false;
    }
    // O prefixo `.nota-sync-` e o fim `.tmp` fazem o sincronizador ignorar este arquivo.
    let prova = pasta.join(".nota-sync-prova.tmp");
    let ok = fs::write(&prova, b"ok").is_ok();
    let _ = fs::remove_file(&prova);
    ok
}

/// Há algum arquivo do usuário na pasta, em qualquer subpasta? Pastas e arquivos ocultos,
/// temporários e atalhos não contam. Pasta que não existe: não há. Uma leitura que falha só é
/// erro se nenhum arquivo apareceu no resto: "não sei" nunca vira "vazia".
pub fn tem_notas(pasta: &Path) -> io::Result<bool> {
    let mut pendentes = vec![pasta.to_path_buf()];
    let mut falha = None;
    while let Some(dir) = pendentes.pop() {
        let entradas = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => {
                falha = Some(e);
                continue;
            }
        };
        for entrada in entradas {
            let lida = entrada.and_then(|e| Ok((e.file_type()?, e)));
            let (tipo, entrada) = match lida {
                Ok(l) => l,
                Err(e) => {
                    falha = Some(e);
                    continue;
                }
            };
            let nome = entrada.file_name();
            let nome = nome.to_string_lossy();
            if nome.starts_with('.') {
                continue;
            }
            if tipo.is_dir() && !eh_temporario_do_app(&nome) {
                pendentes.push(entrada.path());
            } else if tipo.is_file() && !eh_temporario(&nome) {
                return Ok(true);
            }
        }
    }
    match falha {
        Some(e) => Err(e),
        None => Ok(false),
    }
}

const AVISO_INTERNA: &str = "As notas estão na memória interna do app, que o gerenciador de \
     arquivos não enxerga. O app continua nessa pasta porque já há notas nela.";
const AVISO_NAS_DUAS: &str = "Há notas também na memória interna do app. Esta lista mostra as da \
     pasta Android/data; as outras continuam guardadas lá, sem mudança.";

const AVISO_SEM_GRAVAR: &str = "Não estou conseguindo gravar na pasta Android/data (pode ser falta \
     de espaço). As notas aparecem, mas o que você mudar pode não ser salvo.";

fn aviso_externa_ilegivel(e: &io::Error) -> String {
    format!(
        "Não consegui ler a pasta Android/data do app ({e}). Pode haver notas nela; nada foi apagado."
    )
}

fn aviso_interna_ilegivel(e: &io::Error) -> String {
    format!(
        "Não consegui ler a memória interna do app ({e}). Pode haver notas nela; nada foi apagado."
    )
}

/// Junta os avisos que se aplicam num texto só.
fn juntar(avisos: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let todos: Vec<String> = avisos.into_iter().flatten().collect();
    (!todos.is_empty()).then(|| todos.join(" "))
}

/// Escolhe a pasta do cofre entre os `candidatos` externos e a `reserva` interna:
/// - só a interna tem notas: interna (e nenhuma pasta externa é criada);
/// - só a externa tem: externa;
/// - as duas têm: externa, com aviso;
/// - nenhuma: o primeiro candidato utilizável, senão a reserva (com `aviso`).
///
/// Externa com notas continua sendo a escolhida mesmo sem dar para gravar nela (disco cheio):
/// cair na interna mostraria uma lista que não é a do dono.
pub fn escolher(candidatos: &[PathBuf], reserva: PathBuf, aviso: &str) -> Local {
    let interna = tem_notas(&reserva);
    let mut com_notas = None;
    let mut externa_ilegivel = None;
    for c in candidatos {
        match tem_notas(c) {
            Ok(true) => {
                com_notas = Some(c);
                break;
            }
            Ok(false) => {}
            Err(e) => externa_ilegivel = Some(aviso_externa_ilegivel(&e)),
        }
    }
    if let Some(externa) = com_notas {
        let da_interna = match &interna {
            Ok(true) => Some(AVISO_NAS_DUAS.to_string()),
            Ok(false) => None,
            Err(e) => Some(aviso_interna_ilegivel(e)),
        };
        let gravacao = (!utilizavel(externa)).then(|| AVISO_SEM_GRAVAR.to_string());
        return Local {
            raiz: externa.clone(),
            aviso: juntar([da_interna, gravacao]),
        };
    }
    let da_interna = match interna {
        Ok(true) => AVISO_INTERNA.to_string(),
        Err(e) => aviso_interna_ilegivel(&e),
        Ok(false) => match candidatos.iter().find(|c| utilizavel(c)) {
            Some(c) => {
                return Local {
                    raiz: c.clone(),
                    aviso: None,
                };
            }
            None => aviso.to_string(),
        },
    };
    Local {
        raiz: reserva,
        aviso: juntar([Some(da_interna), externa_ilegivel]),
    }
}

/// Nome do arquivo, ao lado do controle da sincronização, que diz a pasta a que ele pertence.
const MARCA_DA_RAIZ: &str = "raiz-do-cofre";

/// O controle da sincronização (`estado.redb`) lista o que havia no cofre; um arquivo dessa
/// lista que não está no disco é apagado do servidor. Com **outra** pasta, ou com a mesma
/// esvaziada por fora (um limpador que apaga `Android/data` com o app fechado), ele apagaria o
/// que o dono não apagou. Por isso o controle só fica se a pasta marcada é `raiz` **e** há nota
/// nela; senão é descartado antes de existir ciclo: sem ele nada é apagado, o próximo ciclo só
/// junta os dois lados. O preço: a última nota apagada de propósito e ainda não enviada volta.
///
/// `Ok(true)` = um controle foi descartado (a tela avisa). Erro = não deu para garantir o
/// descarte, e a sincronização não pode ser ligada.
pub fn amarrar_estado(estado: &Path, raiz: &Path) -> io::Result<bool> {
    amarrar_estado_com(estado, raiz, |bytes| {
        disco::escrever_atomico(estado, MARCA_DA_RAIZ, bytes)
    })
}

fn amarrar_estado_com(
    estado: &Path,
    raiz: &Path,
    gravar_marca: impl FnOnce(&[u8]) -> io::Result<()>,
) -> io::Result<bool> {
    let marca = estado.join(MARCA_DA_RAIZ);
    let banco = Arquivos::em(estado.to_path_buf()).banco();
    let agora = raiz.as_os_str().as_encoded_bytes();
    let mesma = fs::read(&marca).is_ok_and(|antes| antes == agora);
    let sem_controle = matches!(banco.try_exists(), Ok(false));
    if mesma && (sem_controle || matches!(tem_notas(raiz), Ok(true))) {
        return Ok(false);
    }
    let apagar = |arquivo: &Path| match fs::remove_file(arquivo) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    };
    // A marca velha sai primeiro: se a nova não for gravada, a próxima abertura descarta de novo.
    apagar(&marca)?;
    let descartou = apagar(&banco)?;
    let _ = fs::create_dir_all(estado).and_then(|()| gravar_marca(agora));
    Ok(descartou)
}

/// O cofre deste aparelho.
pub fn local_do_cofre() -> Local {
    if cfg!(target_os = "android") {
        let armazenamento = std::env::var("EXTERNAL_STORAGE").ok();
        escolher(
            &candidatos_externos(PACOTE, armazenamento.as_deref()),
            reserva_interna(PACOTE),
            "O Android não deixou criar a pasta Android/data do app. As notas estão na \
             memória interna do app, que o gerenciador de arquivos não enxerga.",
        )
    } else {
        // Fora do Android (testes e prints): `RUSTIDIAN_COFRE` ou uma pasta temporária.
        let raiz = std::env::var_os("RUSTIDIAN_COFRE")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("rustidian-android-cofre"));
        Local { raiz, aviso: None }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn caminho_externo_do_pacote() {
        let c = candidatos_externos("dev.rustidian.app", None);
        assert_eq!(
            c,
            [PathBuf::from(
                "/storage/emulated/0/Android/data/dev.rustidian.app/files/Cofre"
            )]
        );
    }

    #[test]
    fn variavel_de_ambiente_vira_segundo_candidato() {
        let c = candidatos_externos("p.q", Some("/sdcard/"));
        assert_eq!(c.len(), 2);
        assert_eq!(c[1], PathBuf::from("/sdcard/Android/data/p.q/files/Cofre"));
        // Igual ao primeiro: não repete. Vazia: ignora.
        assert_eq!(
            candidatos_externos("p.q", Some("/storage/emulated/0")).len(),
            1
        );
        assert_eq!(candidatos_externos("p.q", Some("")).len(), 1);
    }

    #[test]
    fn escolhe_o_primeiro_que_funciona() {
        let t = tempfile::tempdir().unwrap();
        // Um arquivo no lugar da pasta: criar a pasta falha.
        let ruim = t.path().join("arquivo");
        fs::write(&ruim, "x").unwrap();
        let bom = t.path().join("a").join("b");
        let l = escolher(
            &[ruim.join("sub"), bom.clone()],
            t.path().join("reserva"),
            "aviso",
        );
        assert_eq!(l.raiz, bom);
        assert_eq!(l.aviso, None);
        // A prova de escrita não fica para trás.
        assert_eq!(fs::read_dir(&bom).unwrap().count(), 0);
    }

    #[test]
    fn cai_na_reserva_e_avisa() {
        let t = tempfile::tempdir().unwrap();
        let ruim = t.path().join("arquivo");
        fs::write(&ruim, "x").unwrap();
        let reserva = t.path().join("reserva");
        let l = escolher(&[ruim.join("sub")], reserva.clone(), "motivo");
        assert_eq!(l.raiz, reserva);
        // O candidato debaixo de um arquivo também não pôde ser lido, e o aviso diz.
        assert!(l.aviso.unwrap().starts_with("motivo"));
    }

    #[test]
    fn reserva_interna_usa_o_pacote() {
        assert_eq!(
            reserva_interna("dev.rustidian.app"),
            PathBuf::from("/data/data/dev.rustidian.app/files/Cofre")
        );
    }

    fn gravar(raiz: &Path, rel: &str, texto: &str) {
        let destino = raiz.join(rel);
        fs::create_dir_all(destino.parent().unwrap()).unwrap();
        fs::write(destino, texto).unwrap();
    }

    #[test]
    fn so_arquivo_do_usuario_conta_como_nota() {
        let t = tempfile::tempdir().unwrap();
        let c = t.path().join("Cofre");
        assert!(!tem_notas(&c).unwrap(), "pasta que não existe");
        fs::create_dir_all(c.join("Vazia/funda")).unwrap();
        for rel in [
            ".trash/apagada.md",
            ".obsidian/app.json",
            "A/.stfolder/x",
            ".nota-sync-prova.tmp",
            "A/.nomedia",
            "A/nota.md.tmp",
            "A/nota.md~",
            ".tmpAbC123/dentro.md",
        ] {
            gravar(&c, rel, "x");
        }
        assert!(!tem_notas(&c).unwrap());
        // Qualquer arquivo visível, em qualquer subpasta, mesmo vazio.
        gravar(&c, "Vazia/funda/Ideia çã 🦀.md", "");
        assert!(tem_notas(&c).unwrap());
        // Um arquivo no lugar da pasta: não dá para saber.
        gravar(t.path(), "arquivo", "x");
        assert!(tem_notas(&t.path().join("arquivo")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn subpasta_ilegivel_nao_vira_vazia() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let fechada = t.path().join("Cofre/fechada");
        gravar(&fechada, "n.md", "x");
        fs::set_permissions(&fechada, fs::Permissions::from_mode(0o000)).unwrap();
        let visto = tem_notas(&t.path().join("Cofre"));
        fs::set_permissions(&fechada, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(visto.is_err(), "{visto:?}");
    }

    /// (candidato externo, reserva interna) numa pasta temporária.
    fn duas() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let externa = t.path().join("Android/data/p/files/Cofre");
        let interna = t.path().join("interna/Cofre");
        (t, externa, interna)
    }

    fn pela_regra(externa: &Path, interna: &Path) -> Local {
        escolher(
            &[externa.to_path_buf()],
            interna.to_path_buf(),
            "sem externa",
        )
    }

    #[test]
    fn so_a_interna_tem_notas_e_a_externa_nao_e_criada() {
        let (t, externa, interna) = duas();
        gravar(&interna, "Pasta/n.md", "a\r\n");
        let l = pela_regra(&externa, &interna);
        assert_eq!(l.raiz, interna);
        assert_eq!(l.aviso.as_deref(), Some(AVISO_INTERNA));
        assert!(!t.path().join("Android").exists());
        assert_eq!(fs::read(interna.join("Pasta/n.md")).unwrap(), b"a\r\n");
        // A externa já criada e vazia continua perdendo, e fica como estava.
        fs::create_dir_all(&externa).unwrap();
        assert_eq!(pela_regra(&externa, &interna).raiz, interna);
        assert_eq!(fs::read_dir(&externa).unwrap().count(), 0);
    }

    #[test]
    fn so_a_externa_tem_notas() {
        let (_t, externa, interna) = duas();
        gravar(&externa, "n.md", "a");
        let l = pela_regra(&externa, &interna);
        assert_eq!((l.raiz, l.aviso), (externa, None));
        assert!(!interna.exists());
    }

    #[test]
    fn nenhuma_tem_notas_fica_como_antes() {
        let (_t, externa, interna) = duas();
        gravar(&interna, ".trash/velha.md", "a");
        let l = pela_regra(&externa, &interna);
        assert_eq!((l.raiz, l.aviso), (externa, None));
    }

    #[test]
    fn as_duas_tem_notas_fica_a_externa_com_aviso_e_nada_se_mexe() {
        let (_t, externa, interna) = duas();
        gravar(&interna, "n.md", "dentro");
        gravar(&externa, "n.md", "fora");
        let l = pela_regra(&externa, &interna);
        assert_eq!(l.raiz, externa);
        assert_eq!(l.aviso.as_deref(), Some(AVISO_NAS_DUAS));
        assert_eq!(fs::read_to_string(interna.join("n.md")).unwrap(), "dentro");
        assert_eq!(fs::read_to_string(externa.join("n.md")).unwrap(), "fora");
        assert_eq!(fs::read_dir(&externa).unwrap().count(), 1);
    }

    #[test]
    fn interna_ilegivel_avisa_e_nao_conta_como_vazia() {
        let (t, externa, interna) = duas();
        // Um arquivo no lugar da pasta: a leitura falha.
        gravar(t.path(), "interna/Cofre", "x");
        let l = pela_regra(&externa, &interna);
        assert_eq!(l.raiz, interna);
        assert!(
            l.aviso
                .unwrap()
                .contains("Não consegui ler a memória interna")
        );
        assert!(!externa.exists());
        gravar(&externa, "n.md", "fora");
        let l = pela_regra(&externa, &interna);
        assert_eq!(l.raiz, externa);
        assert!(
            l.aviso
                .unwrap()
                .contains("Não consegui ler a memória interna")
        );
    }

    #[cfg(unix)]
    #[test]
    fn externa_com_notas_e_sem_gravacao_continua_na_externa() {
        use std::os::unix::fs::PermissionsExt;
        let (_t, externa, interna) = duas();
        gravar(&externa, "n.md", "a");
        let modo = |m| fs::set_permissions(&externa, fs::Permissions::from_mode(m)).unwrap();
        modo(0o500);
        let so_externa = pela_regra(&externa, &interna);
        gravar(&interna, "d.md", "b");
        let nas_duas = pela_regra(&externa, &interna);
        modo(0o700);
        assert_eq!(so_externa.raiz, externa);
        assert_eq!(so_externa.aviso.as_deref(), Some(AVISO_SEM_GRAVAR));
        assert_eq!(nas_duas.raiz, externa);
        let aviso = nas_duas.aviso.unwrap();
        assert!(aviso.contains(AVISO_NAS_DUAS) && aviso.contains(AVISO_SEM_GRAVAR));
    }

    #[test]
    fn externa_ilegivel_com_a_interna_escolhida_avisa_que_pode_haver_notas_la() {
        let (t, externa, interna) = duas();
        // Um arquivo no lugar da pasta externa: a leitura falha.
        gravar(t.path(), "Android/data/p/files/Cofre", "x");
        // Interna com notas, e interna vazia (a externa não serve: cai na reserva).
        for com_nota in [false, true] {
            if com_nota {
                gravar(&interna, "n.md", "a");
            }
            let l = pela_regra(&externa, &interna);
            assert_eq!(l.raiz, interna);
            let aviso = l.aviso.unwrap();
            assert!(aviso.contains("Pode haver notas nela"), "{aviso}");
            assert!(aviso.contains("Android/data do app ("), "{aviso}");
        }
    }

    #[test]
    fn o_controle_da_sincronizacao_vale_para_uma_pasta_com_notas() {
        let t = tempfile::tempdir().unwrap();
        let estado = t.path().join("sync");
        let banco = estado.join("estado.redb");
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        gravar(&a, "n.md", "x");
        gravar(&b, "n.md", "x");
        let controle = || gravar(&estado, "estado.redb", "base");
        // Primeira abertura: nada para descartar.
        assert!(!amarrar_estado(&estado, &a).unwrap());
        controle();
        gravar(&estado, "config.json", "{}");
        // Mesma pasta, com notas: fica.
        assert!(!amarrar_estado(&estado, &a).unwrap());
        assert!(banco.exists());
        // Outra pasta: o controle sai (a configuração fica) e a tela avisa.
        assert!(amarrar_estado(&estado, &b).unwrap());
        assert!(!banco.exists());
        assert!(estado.join("config.json").exists());
        assert!(!amarrar_estado(&estado, &b).unwrap());
        // Mesma pasta, esvaziada por fora (sobrou só a lixeira): sai também.
        controle();
        fs::remove_file(b.join("n.md")).unwrap();
        gravar(&b, ".trash/velha.md", "x");
        assert!(amarrar_estado(&estado, &b).unwrap());
        assert!(!banco.exists());
        // Controle de um app antigo, sem marca: não se sabe de que pasta é.
        fs::remove_file(estado.join(MARCA_DA_RAIZ)).unwrap();
        controle();
        assert!(amarrar_estado(&estado, &a).unwrap());
        assert!(!banco.exists());
        // Controle que não dá para descartar (uma pasta no lugar): erro, não se liga nada.
        fs::create_dir_all(banco.join("x")).unwrap();
        assert!(amarrar_estado(&estado, &b).is_err());
    }

    #[test]
    fn marca_que_nao_grava_faz_descartar_de_novo() {
        let t = tempfile::tempdir().unwrap();
        let estado = t.path().join("sync");
        let banco = estado.join("estado.redb");
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        gravar(&a, "n.md", "x");
        gravar(&b, "n.md", "x");
        assert!(!amarrar_estado(&estado, &a).unwrap());
        gravar(&estado, "estado.redb", "base de a");
        let cheio = |_: &[u8]| Err(io::Error::from(io::ErrorKind::StorageFull));
        assert!(amarrar_estado_com(&estado, &b, cheio).unwrap());
        assert!(!banco.exists());
        // A marca de `a` não sobrou: o controle feito agora não passa por ser de `a` nem de `b`.
        assert!(!estado.join(MARCA_DA_RAIZ).exists());
        for raiz in [&a, &b] {
            gravar(&estado, "estado.redb", "base nova");
            assert!(amarrar_estado_com(&estado, raiz, cheio).unwrap());
            assert!(!banco.exists());
        }
    }

    // ---- a raiz trocada contra o servidor de verdade

    mod troca_de_pasta {
        use std::cell::RefCell;
        use std::collections::BTreeMap;
        use std::time::Duration;

        use nota_servidor::{ConfigServidor, ServidorLocal, tokens};
        use nota_sync::cofre::listar_vivos;

        use super::*;
        use crate::logica::agenda::Tempos;
        use crate::logica::cofre::Cofre;
        use crate::logica::sincronia::{Entrada, Fase, Sincronia};
        use crate::servicos::Servicos;

        const FRASE: &str = "uma frase de teste bem longa";
        const LIMITE: Duration = Duration::from_secs(60);

        struct Cena {
            t: tempfile::TempDir,
            dados: tempfile::TempDir,
            servidor: ServidorLocal,
            tokens: RefCell<BTreeMap<String, String>>,
        }

        impl Cena {
            fn nova() -> Self {
                let dados = tempfile::tempdir().unwrap();
                let servidor = ServidorLocal::iniciar(ConfigServidor {
                    dados: dados.path().to_path_buf(),
                    escutar: "127.0.0.1:0".parse().unwrap(),
                    permitir_todas_interfaces: false,
                })
                .unwrap();
                Self {
                    t: tempfile::tempdir().unwrap(),
                    dados,
                    servidor,
                    tokens: RefCell::default(),
                }
            }

            fn entrada(&self, aparelho: &str) -> Entrada {
                let token = self
                    .tokens
                    .borrow_mut()
                    .entry(aparelho.to_string())
                    .or_insert_with(|| tokens::novo(self.dados.path(), aparelho).unwrap())
                    .clone();
                Entrada {
                    servidor: format!("http://{}", self.servidor.endereco()),
                    aparelho: aparelho.into(),
                    token,
                    frase: FRASE.into(),
                }
            }

            fn pasta(&self, nome: &str) -> PathBuf {
                self.t.path().join(nome)
            }

            /// Abre o app com o cofre em `raiz` e o controle em `sync`.
            fn abrir(&self, raiz: &str) -> Servicos {
                let local = Local {
                    raiz: self.pasta(raiz),
                    aviso: None,
                };
                Servicos::de_local_com_estado(local, self.pasta("sync")).unwrap()
            }

            /// O celular com `n` notas na pasta `interna`, já sincronizado e fechado.
            fn celular_sincronizado(&self, n: usize) -> BTreeMap<String, String> {
                let mut notas = BTreeMap::new();
                for i in 0..n {
                    let nome = format!("Anotação {i} 🦀.md");
                    gravar(&self.pasta("interna"), &nome, &format!("texto {i}\n"));
                    notas.insert(nome, format!("texto {i}\n"));
                }
                let app = self.abrir("interna");
                app.sync.conectar(self.entrada("celular")).unwrap();
                ciclo(&app.sync);
                notas
            }

            /// O que um aparelho novo recebe: o que está vivo no servidor.
            fn no_servidor(&self, aparelho: &str) -> BTreeMap<String, String> {
                let app = Servicos::de_local_com_estado(
                    Local {
                        raiz: self.pasta(aparelho),
                        aviso: None,
                    },
                    self.pasta(&format!("{aparelho}-sync")),
                )
                .unwrap();
                app.sync.conectar(self.entrada(aparelho)).unwrap();
                ciclo(&app.sync);
                notas_de(app.cofre.raiz())
            }
        }

        fn recomecou(app: &Servicos) -> bool {
            app.aviso
                .as_deref()
                .is_some_and(|a| a.contains("recomeçado"))
        }

        fn ciclo(sync: &Sincronia) {
            let estado = sync.esperar_ciclo(0, LIMITE).expect("o ciclo terminou");
            assert_eq!(estado.fase, Fase::Sincronizado, "{:?}", estado.erro);
            sync.parar();
        }

        fn notas_de(raiz: &Path) -> BTreeMap<String, String> {
            listar_vivos(raiz)
                .unwrap()
                .into_iter()
                .map(|(k, v)| (k, String::from_utf8(v).unwrap()))
                .collect()
        }

        /// O perigo, sem a barreira: o mesmo controle com outra pasta apaga no servidor.
        #[test]
        fn sem_a_barreira_a_pasta_vazia_apaga_as_notas_do_servidor() {
            let cena = Cena::nova();
            cena.celular_sincronizado(3);
            let vazia = Cofre::abrir(cena.pasta("externa")).unwrap();
            let sync = Sincronia::nova(vazia, Arquivos::em(cena.pasta("sync")), Tempos::default());
            sync.entrar(FRASE).unwrap();
            ciclo(&sync);
            assert_eq!(cena.no_servidor("pc"), BTreeMap::new());
        }

        #[test]
        fn pasta_vazia_no_lugar_nao_apaga_nada_e_recebe_as_notas() {
            // Abaixo e acima da guarda de exclusão em massa (20).
            for n in [3, 25] {
                let cena = Cena::nova();
                let notas = cena.celular_sincronizado(n);
                let app = cena.abrir("externa");
                assert!(recomecou(&app));
                app.sync.entrar(FRASE).unwrap();
                ciclo(&app.sync);
                assert_eq!(notas_de(app.cofre.raiz()), notas);
                assert_eq!(cena.no_servidor("pc"), notas);
                assert_eq!(notas_de(&cena.pasta("interna")), notas);
            }
        }

        #[test]
        fn copia_velha_na_outra_pasta_nao_passa_por_cima_do_servidor() {
            let cena = Cena::nova();
            let notas = cena.celular_sincronizado(3);
            let (nome, texto) = notas.first_key_value().unwrap();
            gravar(&cena.pasta("externa"), nome, "cópia velha\n");
            gravar(&cena.pasta("externa"), "Só de fora.md", "fora\n");
            let app = cena.abrir("externa");
            app.sync.entrar(FRASE).unwrap();
            ciclo(&app.sync);
            let servidor = cena.no_servidor("pc");
            assert_eq!(servidor.get(nome), Some(texto));
            assert_eq!(servidor["Só de fora.md"], "fora\n");
            for (n, t) in &notas {
                assert_eq!(servidor.get(n), Some(t));
            }
            // A versão de fora não se perdeu: virou cópia de conflito (sobe no ciclo seguinte).
            let aqui = notas_de(app.cofre.raiz());
            assert!(
                aqui.iter()
                    .any(|(k, v)| k.contains("conflito") && v == "cópia velha\n"),
                "{aqui:?}"
            );
            // E voltar para a pasta antiga também não apaga nada.
            let app = cena.abrir("interna");
            app.sync.entrar(FRASE).unwrap();
            ciclo(&app.sync);
            let depois = cena.no_servidor("notebook");
            for (n, t) in &servidor {
                assert_eq!(depois.get(n), Some(t));
            }
        }

        /// Um limpador apaga a pasta do cofre com o app fechado: mesma pasta, marca igual.
        #[test]
        fn a_mesma_pasta_esvaziada_por_fora_nao_apaga_no_servidor() {
            // Abaixo da guarda de exclusão em massa (20).
            for n in [3, 12] {
                let cena = Cena::nova();
                let notas = cena.celular_sincronizado(n);
                fs::remove_dir_all(cena.pasta("interna")).unwrap();
                let app = cena.abrir("interna");
                assert!(recomecou(&app));
                app.sync.entrar(FRASE).unwrap();
                ciclo(&app.sync);
                assert_eq!(notas_de(app.cofre.raiz()), notas);
                assert_eq!(cena.no_servidor("pc"), notas);
            }
        }

        /// Banco de verdade feito por um app que ainda não marcava a pasta.
        #[test]
        fn banco_antigo_sem_marca_e_descartado_antes_do_primeiro_ciclo() {
            let cena = Cena::nova();
            let notas = cena.celular_sincronizado(3);
            fs::remove_file(cena.pasta("sync").join(MARCA_DA_RAIZ)).unwrap();
            assert!(cena.pasta("sync").join("estado.redb").exists());
            // O app novo abre em outra pasta, vazia.
            let app = cena.abrir("externa");
            assert!(recomecou(&app));
            app.sync.entrar(FRASE).unwrap();
            ciclo(&app.sync);
            assert_eq!(notas_de(app.cofre.raiz()), notas);
            assert_eq!(cena.no_servidor("pc"), notas);
        }

        #[test]
        fn edicao_e_exclusao_nao_enviadas_sem_base_nao_perdem_nada() {
            let cena = Cena::nova();
            let notas = cena.celular_sincronizado(3);
            let nomes: Vec<&String> = notas.keys().collect();
            gravar(&cena.pasta("interna"), nomes[0], "editada sem enviar\n");
            fs::remove_file(cena.pasta("interna").join(nomes[1])).unwrap();
            fs::remove_file(cena.pasta("sync").join(MARCA_DA_RAIZ)).unwrap();
            let app = cena.abrir("interna");
            app.sync.entrar(FRASE).unwrap();
            let primeiro = app.sync.esperar_ciclo(0, LIMITE).unwrap();
            assert_eq!(primeiro.fase, Fase::Sincronizado, "{:?}", primeiro.erro);
            // O ciclo seguinte sobe a cópia de conflito.
            app.sync.agora();
            app.sync.esperar_ciclo(primeiro.ciclos, LIMITE).unwrap();
            app.sync.parar();
            let aqui = notas_de(app.cofre.raiz());
            // A excluída volta; a editada fica com a versão do servidor e a edição vira cópia.
            for (nome, texto) in &notas {
                assert_eq!(aqui.get(nome), Some(texto));
            }
            let (copia, _) = aqui
                .iter()
                .find(|(k, v)| k.contains("conflito") && *v == "editada sem enviar\n")
                .expect("a edição não enviada virou cópia de conflito");
            let servidor = cena.no_servidor("pc");
            assert_eq!(
                servidor.get(copia).map(String::as_str),
                Some("editada sem enviar\n")
            );
            assert_eq!(servidor, aqui);
        }

        /// Sem conseguir descartar o controle, o app abre e nenhum caminho roda um ciclo.
        #[cfg(unix)]
        #[test]
        fn sem_conseguir_descartar_o_app_abre_e_a_sincronizacao_nao_liga() {
            use std::os::unix::fs::PermissionsExt;
            let cena = Cena::nova();
            let notas = cena.celular_sincronizado(3);
            // Outra pasta, e a do controle sem permissão de apagar (o banco continua inteiro).
            let sync_dir = cena.pasta("sync");
            let modo = |m| fs::set_permissions(&sync_dir, fs::Permissions::from_mode(m)).unwrap();
            gravar(&cena.pasta("externa"), "Só de fora.md", "fora\n");
            modo(0o500);
            let app = cena.abrir("externa");
            assert!(
                app.aviso
                    .as_deref()
                    .unwrap()
                    .contains("Sincronização desligada")
            );
            assert_eq!(notas_de(app.cofre.raiz()).len(), 1);
            assert!(app.sync.entrar(FRASE).is_err());
            assert!(app.sync.conectar(cena.entrada("celular")).is_err());
            app.sync.agora();
            app.sync.voltou();
            app.sync.permitir_exclusao_em_massa_uma_vez();
            app.cofre.salvar_nota("Nova.md", "n\n").unwrap();
            app.sync.observar_gravacoes();
            assert!(app.sync.esperar_ciclo(0, Duration::from_secs(3)).is_none());
            let estado = app.sync.estado();
            assert_eq!(estado.ciclos, 0);
            assert!(estado.erro.unwrap().contains("Sincronização desligada"));
            modo(0o700);
            assert!(sync_dir.join("estado.redb").exists());
            assert_eq!(cena.no_servidor("pc"), notas);
        }
    }
}
