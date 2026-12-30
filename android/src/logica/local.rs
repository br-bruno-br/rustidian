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
//! O controle da sincronização fica fora do cofre e vale para **uma** pasta: se o cofre mudar de
//! pasta, `amarrar_estado` o descarta antes de qualquer ciclo.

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

fn aviso_interna_ilegivel(e: &io::Error) -> String {
    format!(
        "Não consegui ler a memória interna do app ({e}). Pode haver notas nela; nada foi apagado."
    )
}

/// Escolhe a pasta do cofre entre os `candidatos` externos e a `reserva` interna:
/// - só a interna tem notas: interna (e nenhuma pasta externa é criada);
/// - só a externa tem: externa;
/// - as duas têm: externa, com aviso;
/// - nenhuma: o primeiro candidato utilizável, senão a reserva (com `aviso`).
pub fn escolher(candidatos: &[PathBuf], reserva: PathBuf, aviso: &str) -> Local {
    let interna = tem_notas(&reserva);
    let com_notas = candidatos.iter().find(|c| matches!(tem_notas(c), Ok(true)));
    let local = |raiz: PathBuf, aviso: Option<String>| Local { raiz, aviso };
    if let Some(externa) = com_notas
        && utilizavel(externa)
    {
        let aviso = match &interna {
            Ok(true) => Some(AVISO_NAS_DUAS.to_string()),
            Ok(false) => None,
            Err(e) => Some(aviso_interna_ilegivel(e)),
        };
        return local(externa.clone(), aviso);
    }
    match interna {
        Ok(false) => {}
        Ok(true) => return local(reserva, Some(AVISO_INTERNA.to_string())),
        Err(e) => return local(reserva, Some(aviso_interna_ilegivel(&e))),
    }
    match candidatos.iter().find(|c| utilizavel(c)) {
        Some(c) => local(c.clone(), None),
        None => local(reserva, Some(aviso.to_string())),
    }
}

/// Nome do arquivo, ao lado do controle da sincronização, que diz a pasta a que ele pertence.
const MARCA_DA_RAIZ: &str = "raiz-do-cofre";

/// O controle da sincronização (`estado.redb`) lista o que havia no cofre; um arquivo dessa
/// lista que não está no disco é apagado do servidor. Usado com **outra** pasta, ele apagaria o
/// que só está na pasta antiga e mandaria cópias velhas por cima das novas. Por isso, se a pasta
/// marcada não é `raiz` (ou não há marca), o controle é descartado antes de existir ciclo: sem
/// ele nada é apagado, o próximo ciclo só junta os dois lados.
///
/// `Ok(true)` = a pasta mudou e há um controle descartado para avisar. Erro = não deu para
/// garantir o descarte, e a sincronização não pode ser ligada.
pub fn amarrar_estado(estado: &Path, raiz: &Path) -> io::Result<bool> {
    let marca = estado.join(MARCA_DA_RAIZ);
    let agora = raiz.as_os_str().as_encoded_bytes();
    let antes = fs::read(&marca);
    if antes.as_ref().is_ok_and(|a| a == agora) {
        return Ok(false);
    }
    let apagar = |arquivo: &Path| match fs::remove_file(arquivo) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    };
    // A marca velha sai primeiro: se a nova não for gravada, a próxima abertura descarta de novo.
    let tinha_marca = apagar(&marca)?;
    let tinha_controle = apagar(&Arquivos::em(estado.to_path_buf()).banco())?;
    let _ = fs::create_dir_all(estado)
        .and_then(|()| disco::escrever_atomico(estado, MARCA_DA_RAIZ, agora));
    Ok(tinha_marca && tinha_controle)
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
        assert_eq!(l.aviso.as_deref(), Some("motivo"));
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

    #[test]
    fn o_controle_da_sincronizacao_vale_para_uma_pasta_so() {
        let t = tempfile::tempdir().unwrap();
        let estado = t.path().join("sync");
        let banco = estado.join("estado.redb");
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        // Primeira abertura: nada para descartar.
        assert!(!amarrar_estado(&estado, &a).unwrap());
        gravar(&estado, "estado.redb", "base de a");
        gravar(&estado, "config.json", "{}");
        // Mesma pasta: fica.
        assert!(!amarrar_estado(&estado, &a).unwrap());
        assert!(banco.exists());
        // Outra pasta: o controle sai (a configuração fica) e a tela avisa.
        assert!(amarrar_estado(&estado, &b).unwrap());
        assert!(!banco.exists());
        assert!(estado.join("config.json").exists());
        assert!(!amarrar_estado(&estado, &b).unwrap());
        // Controle de um app antigo, sem marca: não se sabe de que pasta é.
        fs::remove_file(estado.join(MARCA_DA_RAIZ)).unwrap();
        gravar(&estado, "estado.redb", "base de quem?");
        assert!(!amarrar_estado(&estado, &b).unwrap());
        assert!(!banco.exists());
        // Controle que não dá para descartar (uma pasta no lugar): erro, não se liga nada.
        fs::create_dir_all(banco.join("x")).unwrap();
        assert!(amarrar_estado(&estado, &a).is_err());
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
                assert!(app.aviso.as_deref().unwrap().contains("mudou"));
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
    }
}
