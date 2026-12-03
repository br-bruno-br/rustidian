//! `nota copias`: a volta de versão dos bancos (histórico e estado da sincronização), pela CLI.
//! Sempre com `--estado` e um cofre temporário: nada toca o estado real do usuário.
use chrono::{TimeZone, Utc};
use rustidian::cli::{self, Saida};
use rustidian::copias::{self, Desfecho, Locais};
use std::fs;
use std::path::{Path, PathBuf};

struct Cenario {
    _pasta: tempfile::TempDir,
    cofre: PathBuf,
    estado: PathBuf,
}

fn cenario() -> Cenario {
    let pasta = tempfile::tempdir().unwrap();
    // A CLI usa o cofre por caminho canônico (como a sincronização): o histórico fica no mesmo.
    let cofre = fs::canonicalize(pasta.path()).unwrap().join("cofre");
    fs::create_dir_all(cofre.join(".rustidian")).unwrap();
    let estado = fs::canonicalize(pasta.path()).unwrap().join("estado");
    fs::create_dir_all(&estado).unwrap();
    Cenario {
        _pasta: pasta,
        cofre,
        estado,
    }
}

impl Cenario {
    fn nota(&self, args: &[&str]) -> Saida {
        let mut todos: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        todos.extend([
            "--cofre".into(),
            self.cofre.to_str().unwrap().into(),
            "--estado".into(),
            self.estado.to_str().unwrap().into(),
        ]);
        cli::executar(&todos, None)
    }

    fn locais(&self) -> Locais {
        Locais::na_pasta_de_estado(&self.cofre, &self.estado)
    }

    fn historico(&self) -> PathBuf {
        self.cofre.join(".rustidian").join("historico.redb")
    }

    fn sync(&self) -> PathBuf {
        self.estado.join("sync.redb")
    }

    /// Faz uma troca de build de A para B, como o app faria ao abrir o cofre.
    fn trocar_de_build(&self, de: &str, para: &str, dia: u32) -> Desfecho {
        let agora = Utc.with_ymd_and_hms(2026, 12, dia, 8, 0, 0).unwrap();
        // O marcador do build anterior (como se ele tivesse aberto o cofre).
        fs::write(
            self.estado.join("build.txt"),
            format!(
                "{de}
"
            ),
        )
        .unwrap();
        copias::ao_abrir_o_cofre(&self.locais(), para, agora)
    }
}

fn arquivo(caminho: &Path, texto: &str) {
    fs::write(caminho, texto).unwrap();
}

#[test]
fn nota_version_mostra_o_build_sem_colidir_com_versao() {
    for flag in ["--version", "-V"] {
        let saida = cli::executar(&[flag.to_owned()], None);
        assert_eq!(saida.codigo, 0, "{}", saida.stderr);
        assert_eq!(saida.stdout, format!("nota {}\n", copias::BUILD));
        assert!(
            saida
                .stdout
                .contains(&format!("{}+", env!("CARGO_PKG_VERSION")))
        );
    }
    // `--versao` segue sendo do `editar`.
    let saida = cli::executar(
        &["buscar".into(), "x".into(), "--versao".into(), "v".into()],
        None,
    );
    assert_eq!(saida.codigo, 2);
    assert!(
        saida.stderr.contains("--texto e --versao só valem"),
        "{}",
        saida.stderr
    );
}

#[test]
fn sem_copias_a_lista_diz_que_ainda_nao_ha() {
    let c = cenario();
    let saida = c.nota(&["copias"]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert!(saida.stdout.contains("Nenhuma cópia"), "{}", saida.stdout);
    let json = c.nota(&["copias", "--json"]);
    assert_eq!(json.stdout.trim(), "[]");
}

#[test]
fn lista_e_restaura_pela_cli() {
    let c = cenario();
    arquivo(&c.historico(), "historico do build A");
    arquivo(&c.sync(), "sync do build A");
    let Desfecho::Copiou { .. } = c.trocar_de_build("0.1.6+aaaaaaaaaaaa", "0.1.7+bbbbbbbbbbbb", 2)
    else {
        panic!("devia copiar");
    };
    // O build B mexeu nos bancos.
    arquivo(&c.historico(), "historico do build B (formato novo)");
    arquivo(&c.sync(), "sync do build B");

    let lista = c.nota(&["copias"]);
    assert_eq!(lista.codigo, 0, "{}", lista.stderr);
    assert!(
        lista.stdout.contains("20261202-080000_0.1.6+aaaaaaaaaaaa"),
        "{}",
        lista.stdout
    );
    assert!(
        lista.stdout.contains("2026-12-02 08:00:00"),
        "{}",
        lista.stdout
    );
    assert!(
        lista.stdout.contains("historico.redb, sync.redb"),
        "{}",
        lista.stdout
    );
    assert!(
        lista.stdout.contains("nota copias restaurar <id>"),
        "{}",
        lista.stdout
    );

    let json = c.nota(&["copias", "--json"]);
    let valor: serde_json::Value = serde_json::from_str(&json.stdout).unwrap();
    assert_eq!(valor[0]["id"], "20261202-080000_0.1.6+aaaaaaaaaaaa");
    assert_eq!(valor[0]["build"], "0.1.6+aaaaaaaaaaaa");
    assert_eq!(valor[0]["tamanho"], 35);

    let saida = c.nota(&["copias", "restaurar", "20261202"]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert!(
        saida
            .stdout
            .contains("Restaurado: historico.redb, sync.redb."),
        "{}",
        saida.stdout
    );
    assert!(
        saida.stdout.contains("antes-de-restaurar"),
        "{}",
        saida.stdout
    );
    assert_eq!(
        fs::read_to_string(c.historico()).unwrap(),
        "historico do build A"
    );
    assert_eq!(fs::read_to_string(c.sync()).unwrap(), "sync do build A");
    // Os de antes ficaram guardados.
    let guardada = copias::listar(&c.locais())
        .into_iter()
        .find(|k| k.build == "antes-de-restaurar")
        .expect("cópia antes-de-restaurar");
    assert_eq!(
        fs::read_to_string(guardada.pasta.join("historico.redb")).unwrap(),
        "historico do build B (formato novo)"
    );
}

#[test]
fn restaurar_recusa_com_o_banco_aberto() {
    let c = cenario();
    drop(redb::Database::create(c.historico()).unwrap());
    c.trocar_de_build("0.1.6+aaaaaaaaaaaa", "0.1.7+bbbbbbbbbbbb", 2);
    let aberto = redb::Database::open(c.historico()).unwrap();
    let saida = c.nota(&["copias", "restaurar", "20261202"]);
    assert_eq!(saida.codigo, 1);
    assert!(
        saida.stderr.contains("aberto por outro processo"),
        "{}",
        saida.stderr
    );
    assert!(
        saida.stderr.contains("Feche o Rustidian"),
        "{}",
        saida.stderr
    );
    assert_eq!(
        copias::listar(&c.locais()).len(),
        1,
        "nenhuma cópia de segurança nova"
    );
    drop(aberto);
}

#[test]
fn restaurar_um_id_que_nao_existe_diz_como_listar() {
    let c = cenario();
    let saida = c.nota(&["copias", "restaurar", "2099"]);
    assert_eq!(saida.codigo, 1);
    assert!(saida.stderr.contains("Não há cópia"), "{}", saida.stderr);
    assert!(saida.stderr.contains("nota copias"), "{}", saida.stderr);
}

#[test]
fn uso_errado_do_comando_copias() {
    let c = cenario();
    for args in [
        &["copias", "apagar"][..],
        &["copias", "restaurar"],
        &["copias", "restaurar", "a", "b"],
        &["copias", "restaurar", "a", "--json"],
        &["copias", "--limite", "3"],
    ] {
        let saida = c.nota(args);
        assert_eq!(saida.codigo, 2, "{args:?}: {}", saida.stderr);
    }
}

#[test]
fn o_servico_e_o_pareamento_copiam_os_bancos_antes_do_estado_da_sincronizacao() {
    let c = cenario();
    arquivo(&c.sync(), "sync de um build velho");
    arquivo(c.estado.join("build.txt").as_path(), "0.0.1+velho\n");
    // `conectar` sem --servidor falha ao validar, mas só depois da cópia (antes do estado).
    let saida = c.nota(&["conectar"]);
    assert_ne!(saida.codigo, 0);
    let lista = copias::listar(&c.locais());
    assert_eq!(lista.len(), 1, "{}{}", saida.stdout, saida.stderr);
    assert_eq!(lista[0].build, "0.0.1+velho");
    assert_eq!(
        fs::read_to_string(lista[0].pasta.join("sync.redb")).unwrap(),
        "sync de um build velho"
    );
    assert_eq!(
        fs::read_to_string(c.estado.join("build.txt"))
            .unwrap()
            .trim(),
        copias::BUILD
    );
    // Rodar de novo, no mesmo build, não copia mais.
    c.nota(&["conectar"]);
    assert_eq!(copias::listar(&c.locais()).len(), 1);
}
