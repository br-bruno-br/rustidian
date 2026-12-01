//! O binário `nota` (H1 do plano headless): cofre em pasta, só leitura, saída em texto e em JSON.
//!
//! Cada teste roda o executável de verdade (`CARGO_BIN_EXE_nota`) sobre um cofre temporário, com a
//! pasta de estado do app trocada por outra temporária, e sem rede.
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime},
};
use tempfile::{TempDir, tempdir};

struct Saida {
    codigo: i32,
    stdout: String,
    stderr: String,
}

impl Saida {
    fn linhas(&self) -> Vec<&str> {
        self.stdout.lines().collect()
    }
    fn json(&self) -> Value {
        serde_json::from_str(&self.stdout)
            .unwrap_or_else(|erro| panic!("JSON inválido ({erro}): {:?}", self.stdout))
    }
}

/// Um cofre pequeno e a pasta de estado que o `nota` usa nos testes.
struct Cenario {
    cofre: TempDir,
    estado: TempDir,
}

type Retrato = Vec<(PathBuf, bool, u64, Option<SystemTime>)>;

impl Cenario {
    fn novo() -> Self {
        let cofre = tempdir().unwrap();
        let raiz = cofre.path();
        fs::create_dir_all(raiz.join("projetos")).unwrap();
        fs::create_dir_all(raiz.join("Receitas")).unwrap();
        fs::create_dir_all(raiz.join(".obsidian")).unwrap();
        fs::write(raiz.join(".obsidian/app.json"), "{}").unwrap();
        fs::write(
            raiz.join("Inicio.md"),
            "---\naliases: [Casa]\ntags: [base]\n---\n# Início\n\nVeja [[Cafeteira]] e [[Projeto Alfa]].\n",
        )
        .unwrap();
        // Esta nota usa CRLF, como as do Obsidian no Windows.
        fs::write(
            raiz.join("Cafeteira.md"),
            "# Cafeteira\r\n\r\nA cafeteira moka faz café forte. #cozinha\r\n\r\nVeja também [[Inicio]].\r\n",
        )
        .unwrap();
        fs::write(
            raiz.join("projetos/Projeto Alfa.md"),
            "---\ntags: [projeto]\nstatus: ativo\n---\n# Projeto Alfa\n\nRelacionado à [[Inicio]]. Prazo: sexta.\n",
        )
        .unwrap();
        // Cita a Cafeteira e o Projeto Alfa em texto, sem link.
        fs::write(
            raiz.join("Diario.md"),
            "# Diário\n\nHoje tomei café na cafeteira da vó. #diario\n\nFalei do Projeto Alfa sem link.\n",
        )
        .unwrap();
        fs::write(
            raiz.join("Receitas/Bolo.md"),
            "# Bolo\n\nBolo de cenoura com cobertura. #cozinha/doce\n",
        )
        .unwrap();
        Self {
            cofre,
            estado: tempdir().unwrap(),
        }
    }

    fn raiz(&self) -> &Path {
        self.cofre.path()
    }

    fn comando(&self) -> Command {
        let mut comando = Command::new(env!("CARGO_BIN_EXE_nota"));
        comando
            .env_remove("NOTA_COFRE")
            .env_remove("RUSTIDIAN_DEFAULT_VAULT")
            .env_remove("RUST_NOTES_DEFAULT_VAULT")
            .env("LOCALAPPDATA", self.estado.path())
            .env("XDG_STATE_HOME", self.estado.path())
            .env("HOME", self.estado.path())
            .env("USERPROFILE", self.estado.path());
        comando
    }

    /// `nota <args> --cofre <cofre>`.
    fn nota(&self, args: &[&str]) -> Saida {
        let mut comando = self.comando();
        comando.args(args).arg("--cofre").arg(self.raiz());
        executar(comando)
    }
}

fn executar(mut comando: Command) -> Saida {
    let saida = comando.output().expect("rodar o nota");
    Saida {
        codigo: saida.status.code().expect("o nota terminou por sinal"),
        stdout: String::from_utf8(saida.stdout).expect("stdout em UTF-8"),
        stderr: String::from_utf8(saida.stderr).expect("stderr em UTF-8"),
    }
}

/// Tudo o que há na pasta (tipo, tamanho, data de modificação), para provar que nada mudou.
fn retrato(pasta: &Path) -> Retrato {
    fn andar(base: &Path, pasta: &Path, dentro: &mut Retrato) {
        for entrada in fs::read_dir(pasta).unwrap() {
            let entrada = entrada.unwrap();
            let metadados = entrada.metadata().unwrap();
            let relativo = entrada.path().strip_prefix(base).unwrap().to_owned();
            // A data de uma pasta no NTFS demora a se acertar depois que se cria algo nela, e muda
            // sem que ninguém escreva: só os arquivos entram com a data.
            let modificado = metadados
                .is_file()
                .then(|| metadados.modified().ok())
                .flatten();
            dentro.push((relativo, metadados.is_dir(), metadados.len(), modificado));
            if metadados.is_dir() {
                andar(base, &entrada.path(), dentro);
            }
        }
    }
    let mut dentro = Vec::new();
    andar(pasta, pasta, &mut dentro);
    dentro.sort();
    dentro
}

/// O que mudou entre dois retratos (o que sumiu, apareceu ou foi alterado), para a mensagem do teste.
fn diferencas(antes: &Retrato, depois: &Retrato) -> Vec<String> {
    let mut mudou: Vec<String> = antes
        .iter()
        .filter(|item| !depois.contains(item))
        .map(|item| format!("antes: {item:?}"))
        .collect();
    mudou.extend(
        depois
            .iter()
            .filter(|item| !antes.contains(item))
            .map(|item| format!("depois: {item:?}")),
    );
    mudou
}

fn caminhos(valor: &Value, campo: &str) -> Vec<String> {
    let mut lista: Vec<String> = valor
        .as_array()
        .expect("lista JSON")
        .iter()
        .map(|item| item[campo].as_str().expect("texto").to_owned())
        .collect();
    lista.sort();
    lista
}

#[test]
fn ler_aceita_nome_caminho_e_devolve_os_bytes_da_nota_com_crlf() {
    let cenario = Cenario::novo();
    let original = fs::read_to_string(cenario.raiz().join("Cafeteira.md")).unwrap();
    assert!(original.contains("\r\n"));
    for pedido in ["Cafeteira", "Cafeteira.md"] {
        let saida = cenario.nota(&["ler", pedido]);
        assert_eq!(saida.codigo, 0, "{pedido}: {}", saida.stderr);
        assert_eq!(saida.stdout, original, "{pedido}");
    }
    let saida = cenario.nota(&["ler", "projetos/Projeto Alfa"]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert!(saida.stdout.contains("# Projeto Alfa"));
    // Só o nome, sem a pasta, como um [[link]] resolve; e o nome com espaço sem aspas.
    let saida = cenario.nota(&["ler", "Projeto", "Alfa"]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert!(saida.stdout.contains("Prazo: sexta."));

    let saida = cenario.nota(&["ler", "Cafeteira", "--json"]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let json = saida.json();
    assert_eq!(json["caminho"], "Cafeteira.md");
    assert_eq!(json["titulo"], "Cafeteira");
    assert_eq!(json["texto"].as_str().unwrap(), original);
    assert_eq!(json["tags"], serde_json::json!(["cozinha"]));
    let json = cenario.nota(&["ler", "Inicio", "--json"]).json();
    assert_eq!(json["apelidos"], serde_json::json!(["Casa"]));
    assert_eq!(json["tags"], serde_json::json!(["base"]));
}

#[test]
fn ler_nota_inexistente_ou_fora_do_cofre_sai_com_1_e_uma_mensagem() {
    let cenario = Cenario::novo();
    for pedido in ["Nao existe", "../fora", "Cafeteira2.md"] {
        let saida = cenario.nota(&["ler", pedido]);
        assert_eq!(saida.codigo, 1, "{pedido}");
        assert!(saida.stdout.is_empty(), "{pedido}");
        assert!(!saida.stderr.trim().is_empty(), "{pedido}");
        assert_eq!(saida.stderr.trim().lines().count(), 1, "mensagem curta");
    }
}

#[test]
fn ler_avisa_quando_o_nome_serve_para_varias_notas() {
    let cenario = Cenario::novo();
    fs::create_dir_all(cenario.raiz().join("a")).unwrap();
    fs::create_dir_all(cenario.raiz().join("b")).unwrap();
    fs::write(cenario.raiz().join("a/Repetida.md"), "primeira\n").unwrap();
    fs::write(cenario.raiz().join("b/Repetida.md"), "segunda\n").unwrap();
    let saida = cenario.nota(&["ler", "Repetida"]);
    assert_eq!(saida.codigo, 1);
    assert!(saida.stderr.contains("a/Repetida.md") && saida.stderr.contains("b/Repetida.md"));
    assert_eq!(cenario.nota(&["ler", "b/Repetida"]).stdout, "segunda\n");
}

#[test]
fn listar_mostra_as_notas_e_filtra_por_pasta_e_por_tag() {
    let cenario = Cenario::novo();
    let saida = cenario.nota(&["listar"]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(
        saida.linhas(),
        [
            "Cafeteira.md",
            "Diario.md",
            "Inicio.md",
            "projetos/Projeto Alfa.md",
            "Receitas/Bolo.md"
        ]
    );

    let saida = cenario.nota(&["listar", "--pasta", "projetos"]);
    assert_eq!(saida.linhas(), ["projetos/Projeto Alfa.md"]);

    // A tag pai alcança as filhas (#cozinha/doce), como `tag:` na consulta.
    let saida = cenario.nota(&["listar", "--tag", "cozinha"]);
    assert_eq!(saida.linhas(), ["Cafeteira.md", "Receitas/Bolo.md"]);
    let saida = cenario.nota(&["listar", "--tag", "#projeto", "--pasta", "projetos"]);
    assert_eq!(saida.linhas(), ["projetos/Projeto Alfa.md"]);

    let json = cenario
        .nota(&["listar", "--tag", "cozinha", "--json"])
        .json();
    assert_eq!(
        caminhos(&json, "caminho"),
        ["Cafeteira.md", "Receitas/Bolo.md"]
    );
    assert_eq!(json[0]["titulo"], "Cafeteira");
    assert_eq!(json[0]["tags"], serde_json::json!(["cozinha"]));

    for filtro in [
        &["--tag", "inexistente"][..],
        &["--pasta", "nao-existe"][..],
    ] {
        let mut args = vec!["listar"];
        args.extend(filtro);
        let saida = cenario.nota(&args);
        assert_eq!(saida.codigo, 1, "{filtro:?}");
        assert!(saida.stdout.is_empty() && !saida.stderr.trim().is_empty());
    }
    let saida = cenario.nota(&["listar", "--tag", "inexistente", "--json"]);
    assert_eq!((saida.codigo, saida.stdout.trim()), (1, "[]"));
}

#[test]
fn buscar_mostra_caminho_linha_e_trecho_sem_o_cr_do_crlf() {
    let cenario = Cenario::novo();
    let saida = cenario.nota(&["buscar", "moka"]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(
        saida.linhas(),
        ["Cafeteira.md:3: A cafeteira moka faz café forte. #cozinha"]
    );
    assert!(!saida.stdout.contains('\r'));

    let json = cenario.nota(&["buscar", "moka", "--json"]).json();
    assert_eq!(json.as_array().unwrap().len(), 1);
    assert_eq!(json[0]["caminho"], "Cafeteira.md");
    assert_eq!(json[0]["linha"], 3);
    assert!(json[0]["trecho"].as_str().unwrap().contains("moka"));

    // Outra caixa: é a mesma busca do app.
    let saida = cenario.nota(&["buscar", "CAFÉ"]);
    assert_eq!(saida.codigo, 0);
    assert_eq!(saida.linhas().len(), 2);
    let saida = cenario.nota(&["buscar", "café", "--limite", "1"]);
    assert_eq!(saida.linhas().len(), 1);
    assert!(saida.stdout.starts_with("Cafeteira.md:"));
    let saida = cenario.nota(&["buscar", "café", "--limite=1", "--json"]);
    assert_eq!(saida.json().as_array().unwrap().len(), 1);

    // Os operadores do app valem aqui; a nota achada só pela tag vem sem linha.
    let saida = cenario.nota(&["buscar", "tag:cozinha"]);
    assert_eq!(saida.codigo, 0);
    assert_eq!(saida.linhas(), ["Cafeteira.md", "Receitas/Bolo.md"]);
    let json = cenario.nota(&["buscar", "tag:cozinha", "--json"]).json();
    assert!(json[0]["linha"].is_null() && json[0]["trecho"].is_null());
}

#[test]
fn buscar_sem_resultado_sai_com_1_e_json_vazio() {
    let cenario = Cenario::novo();
    let saida = cenario.nota(&["buscar", "zzzinexistente"]);
    assert_eq!(saida.codigo, 1);
    assert!(saida.stdout.is_empty() && !saida.stderr.trim().is_empty());
    let saida = cenario.nota(&["buscar", "zzzinexistente", "--json"]);
    assert_eq!((saida.codigo, saida.stdout.trim()), (1, "[]"));
}

#[test]
fn backlinks_lista_quem_linka_com_a_linha_e_o_trecho() {
    let cenario = Cenario::novo();
    let saida = cenario.nota(&["backlinks", "Inicio"]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let linhas = saida.linhas();
    assert_eq!(linhas.len(), 2, "{linhas:?}");
    assert!(linhas[0].starts_with("Cafeteira.md:5: ") && linhas[0].contains("[[Inicio]]"));
    assert!(linhas[1].starts_with("projetos/Projeto Alfa.md:7: "));
    assert!(!saida.stdout.contains('\r'));

    let json = cenario.nota(&["backlinks", "Inicio", "--json"]).json();
    assert_eq!(
        caminhos(&json, "origem"),
        ["Cafeteira.md", "projetos/Projeto Alfa.md"]
    );
    assert!(json[0]["linha"].is_u64());
    assert!(json[0]["trecho"].as_str().unwrap().contains("[[Inicio]]"));

    // Quem não tem ninguém linkando, e a nota que não existe.
    let saida = cenario.nota(&["backlinks", "Diario"]);
    assert_eq!(saida.codigo, 1);
    assert!(saida.stdout.is_empty() && !saida.stderr.trim().is_empty());
    let saida = cenario.nota(&["backlinks", "Fantasma"]);
    assert_eq!(saida.codigo, 1);
    assert!(saida.stderr.contains("Fantasma"));
}

#[test]
fn mencoes_acha_o_nome_sem_link_e_ignora_quem_ja_linka() {
    let cenario = Cenario::novo();
    let saida = cenario.nota(&["mencoes", "Cafeteira"]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(
        saida.linhas(),
        ["Diario.md:3: Hoje tomei café na cafeteira da vó. #diario"]
    );
    let json = cenario.nota(&["mencoes", "Cafeteira", "--json"]).json();
    assert_eq!(json.as_array().unwrap().len(), 1);
    assert_eq!(json[0]["origem"], "Diario.md");
    assert_eq!(json[0]["linha"], 3);
    // Ninguém cita o "Inicio" nem o apelido dele sem link.
    let saida = cenario.nota(&["mencoes", "Inicio"]);
    assert_eq!(saida.codigo, 1);
    assert!(saida.stdout.is_empty() && !saida.stderr.trim().is_empty());
    assert_eq!(cenario.nota(&["mencoes", "Fantasma"]).codigo, 1);
}

#[test]
fn consulta_usa_a_linguagem_de_busca_do_app() {
    let cenario = Cenario::novo();
    let saida = cenario.nota(&["consulta", "tag:cozinha -file:bolo"]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(saida.linhas(), ["Cafeteira.md"]);
    // A expressão pode vir em vários argumentos; um `-` na frente é negação, não opção.
    let saida = cenario.nota(&["consulta", "tag:cozinha", "-file:bolo"]);
    assert_eq!(saida.linhas(), ["Cafeteira.md"]);
    let saida = cenario.nota(&["consulta", "[status:ativo]"]);
    assert_eq!(saida.linhas(), ["projetos/Projeto Alfa.md"]);
    let saida = cenario.nota(&["consulta", "path:receitas OR file:diario"]);
    assert_eq!(saida.linhas(), ["Diario.md", "Receitas/Bolo.md"]);

    let json = cenario.nota(&["consulta", "tag:cozinha", "--json"]).json();
    assert_eq!(
        caminhos(&json, "caminho"),
        ["Cafeteira.md", "Receitas/Bolo.md"]
    );
    assert_eq!(json[0]["titulo"], "Cafeteira");

    let saida = cenario.nota(&["consulta", "tag:nunca"]);
    assert_eq!(saida.codigo, 1);
    assert!(saida.stdout.is_empty() && !saida.stderr.trim().is_empty());
    // Expressão que não fecha: uso errado.
    let saida = cenario.nota(&["consulta", "(tag:cozinha"]);
    assert_eq!(saida.codigo, 2);
    assert!(!saida.stderr.trim().is_empty());
}

#[test]
fn uso_errado_sai_com_2_e_explica() {
    let cenario = Cenario::novo();
    // Sem argumentos, comando desconhecido, falta o texto, opção desconhecida ou fora do lugar.
    let sem_nada = executar(cenario.comando());
    assert_eq!(sem_nada.codigo, 2);
    assert!(sem_nada.stdout.is_empty() && !sem_nada.stderr.trim().is_empty());
    for args in [
        &["voar"][..],
        &["buscar"][..],
        &["ler"][..],
        &["listar", "--cor", "azul"][..],
        &["listar", "extra"][..],
        &["ler", "Inicio", "--pasta", "x"][..],
        &["buscar", "x", "--tag", "y"][..],
        &["buscar", "x", "--limite", "abc"][..],
        &["buscar", "x", "--limite", "0"][..],
        &["buscar", "x", "--limite"][..],
    ] {
        let saida = cenario.nota(args);
        assert_eq!(saida.codigo, 2, "{args:?}: {}", saida.stderr);
        assert!(saida.stdout.is_empty(), "{args:?}");
        assert!(!saida.stderr.trim().is_empty(), "{args:?}");
    }
    // `--cofre` sem valor.
    let mut comando = cenario.comando();
    comando.args(["buscar", "x", "--cofre"]);
    assert_eq!(executar(comando).codigo, 2);
    // Falta o cofre (nem --cofre nem NOTA_COFRE) e cofre que não é pasta.
    let mut comando = cenario.comando();
    comando.arg("listar");
    let saida = executar(comando);
    assert_eq!(saida.codigo, 2);
    assert!(saida.stderr.contains("NOTA_COFRE"));
    let arquivo = cenario.raiz().join("Inicio.md");
    for cofre in [Path::new("pasta/que/nao/existe"), arquivo.as_path()] {
        let mut comando = cenario.comando();
        comando.args(["listar", "--cofre"]).arg(cofre);
        let saida = executar(comando);
        assert_eq!(saida.codigo, 2, "{}", cofre.display());
        assert!(saida.stdout.is_empty() && !saida.stderr.trim().is_empty());
    }
}

#[test]
fn a_variavel_nota_cofre_vale_e_a_ajuda_sai_com_0() {
    let cenario = Cenario::novo();
    let mut comando = cenario.comando();
    comando
        .args(["listar", "--tag", "base"])
        .env("NOTA_COFRE", cenario.raiz());
    let saida = executar(comando);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(saida.linhas(), ["Inicio.md"]);
    // --cofre ganha da variável.
    let outro = tempdir().unwrap();
    let mut comando = cenario.comando();
    comando
        .args(["listar", "--cofre"])
        .arg(cenario.raiz())
        .env("NOTA_COFRE", outro.path());
    assert_eq!(executar(comando).linhas().len(), 5);

    let mut comando = cenario.comando();
    comando.arg("--ajuda");
    let saida = executar(comando);
    assert_eq!(saida.codigo, 0);
    for palavra in [
        "buscar",
        "ler",
        "listar",
        "backlinks",
        "mencoes",
        "consulta",
        "--json",
        "NOTA_COFRE",
    ] {
        assert!(saida.stdout.contains(palavra), "{palavra}");
    }
}

#[test]
fn nenhum_comando_escreve_no_cofre() {
    let cenario = Cenario::novo();
    let antes = retrato(cenario.raiz());
    for args in [
        &["listar"][..],
        &["listar", "--tag", "cozinha", "--json"][..],
        &["ler", "Cafeteira"][..],
        &["ler", "Fantasma"][..],
        &["buscar", "café"][..],
        &["buscar", "café", "--json"][..],
        &["backlinks", "Inicio"][..],
        &["mencoes", "Cafeteira", "--json"][..],
        &["consulta", "tag:cozinha"][..],
        &["consulta", "(x"][..],
    ] {
        cenario.nota(args);
    }
    assert_eq!(
        diferencas(&antes, &retrato(cenario.raiz())),
        Vec::<String>::new()
    );
}

/// 1200 notas a mais, todas "velhas" (a foto só confia em arquivo com mais de 2 s).
fn cofre_grande(raiz: &Path) {
    let velho = SystemTime::now() - Duration::from_secs(3600);
    for pasta in 0..12 {
        let dir = raiz.join(format!("pasta{pasta:02}"));
        fs::create_dir_all(&dir).unwrap();
        for nota in 0..100 {
            let arquivo = dir.join(format!("Nota {pasta:02}-{nota:03}.md"));
            fs::write(
                &arquivo,
                format!(
                    "# Nota {pasta}-{nota}\n\nTexto da nota {nota}, com a palavra rara-{} e [[Nota {pasta:02}-000]].\n",
                    pasta * 100 + nota
                ),
            )
            .unwrap();
            fs::OpenOptions::new()
                .write(true)
                .open(&arquivo)
                .unwrap()
                .set_modified(velho)
                .unwrap();
        }
    }
}

#[test]
fn a_segunda_chamada_num_cofre_grande_le_a_foto_do_indice_fora_do_cofre() {
    let cenario = Cenario::novo();
    cofre_grande(cenario.raiz());
    // As 5 notas do cenário também ficam velhas, para entrarem na foto.
    let velho = SystemTime::now() - Duration::from_secs(3600);
    for nota in [
        "Inicio.md",
        "Cafeteira.md",
        "Diario.md",
        "projetos/Projeto Alfa.md",
        "Receitas/Bolo.md",
    ] {
        fs::OpenOptions::new()
            .write(true)
            .open(cenario.raiz().join(nota))
            .unwrap()
            .set_modified(velho)
            .unwrap();
    }
    let antes = retrato(cenario.raiz());

    let primeira = cenario.nota(&["buscar", "rara-777", "--verboso"]);
    assert_eq!(primeira.codigo, 0, "{}", primeira.stderr);
    assert!(primeira.stderr.contains("0 da foto"), "{}", primeira.stderr);
    assert!(
        primeira.stderr.contains("foto gravada"),
        "{}",
        primeira.stderr
    );
    let segunda = cenario.nota(&["buscar", "rara-777", "--verboso"]);
    assert_eq!(segunda.stdout, primeira.stdout);
    assert!(
        segunda.stderr.contains("1205 da foto"),
        "{}",
        segunda.stderr
    );
    assert!(segunda.stderr.contains(", 0 lidas"), "{}", segunda.stderr);

    // A foto mora na pasta de estado, nunca no cofre.
    assert_eq!(
        diferencas(&antes, &retrato(cenario.raiz())),
        Vec::<String>::new()
    );
    let fotos = retrato(cenario.estado.path());
    assert!(
        fotos
            .iter()
            .any(|(caminho, ..)| caminho.extension().is_some_and(|ext| ext == "photo")),
        "{fotos:?}"
    );
    // Sem foto, o resultado é o mesmo.
    let sem = cenario.nota(&["buscar", "rara-777", "--sem-foto", "--verboso"]);
    assert_eq!(sem.stdout, primeira.stdout);
    assert!(sem.stderr.contains("0 da foto"));
}

// ---------------------------------------------------------------------------------------------
// Escrita (H4): criar, editar e acrescentar
// ---------------------------------------------------------------------------------------------

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

impl Cenario {
    /// `nota <args> --cofre <cofre>` com `entrada` no stdin.
    fn nota_com_stdin(&self, args: &[&str], entrada: &[u8]) -> Saida {
        use std::io::Write;
        use std::process::Stdio;
        let mut comando = self.comando();
        comando
            .args(args)
            .arg("--cofre")
            .arg(self.raiz())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut filho = comando.spawn().expect("rodar o nota");
        let mut stdin = filho.stdin.take().unwrap();
        let entrada = entrada.to_vec();
        // Numa thread: com 1 MB o pipe enche e o filho pode recusar antes de ler tudo.
        let escritor = std::thread::spawn(move || {
            let _ = stdin.write_all(&entrada);
        });
        let saida = filho.wait_with_output().expect("esperar o nota");
        let _ = escritor.join();
        Saida {
            codigo: saida.status.code().expect("o nota terminou por sinal"),
            stdout: String::from_utf8(saida.stdout).expect("stdout em UTF-8"),
            stderr: String::from_utf8(saida.stderr).expect("stderr em UTF-8"),
        }
    }

    fn bytes(&self, relativo: &str) -> Vec<u8> {
        fs::read(self.raiz().join(relativo)).unwrap()
    }

    /// Arquivo escondido ou temporário que a gravação deixou (fora do `.obsidian`).
    fn sobras(&self) -> Vec<String> {
        retrato(self.raiz())
            .into_iter()
            .map(|(caminho, ..)| caminho)
            .filter(|caminho| !caminho.starts_with(".obsidian"))
            .filter(|caminho| {
                caminho.components().any(|parte| {
                    let nome = parte.as_os_str().to_string_lossy();
                    nome.starts_with('.') || nome.ends_with(".tmp")
                })
            })
            .map(|caminho| caminho.display().to_string())
            .collect()
    }
}

#[test]
fn ler_json_traz_a_versao_sha256_e_o_texto_puro_continua_igual() {
    let cenario = Cenario::novo();
    for (nota, arquivo) in [("Cafeteira", "Cafeteira.md"), ("Inicio", "Inicio.md")] {
        let json = cenario.nota(&["ler", nota, "--json"]).json();
        assert_eq!(
            json["versao"],
            sha256_hex(&cenario.bytes(arquivo)),
            "{nota}"
        );
        for campo in ["caminho", "titulo", "tags", "apelidos", "texto"] {
            assert!(json.get(campo).is_some(), "{nota}: {campo}");
        }
    }
    // Sem --json a saída é o texto exato, sem versão.
    let puro = cenario.nota(&["ler", "Inicio"]);
    assert_eq!(puro.stdout.as_bytes(), cenario.bytes("Inicio.md"));
}

#[test]
fn criar_grava_pelo_argumento_e_pelo_stdin_e_recusa_o_que_ja_existe() {
    let cenario = Cenario::novo();
    let saida = cenario.nota(&[
        "criar",
        "Ideias/Primeira",
        "--texto",
        "# Primeira\n\nOlá.\n",
    ]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(
        cenario.bytes("Ideias/Primeira.md"),
        "# Primeira\n\nOlá.\n".as_bytes()
    );
    assert!(
        saida.stdout.contains("Ideias/Primeira.md"),
        "{}",
        saida.stdout
    );

    // O caminho pode ter espaços sem aspas, como em `nota ler`; o texto vem do stdin.
    let saida = cenario.nota_com_stdin(
        &["criar", "Ideias/Segunda", "ideia", "--json"],
        "do stdin\n".as_bytes(),
    );
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let json = saida.json();
    assert_eq!(json["caminho"], "Ideias/Segunda ideia.md");
    assert_eq!(json["criada"], true);
    assert_eq!(cenario.bytes("Ideias/Segunda ideia.md"), b"do stdin\n");
    assert_eq!(json["versao"], sha256_hex(b"do stdin\n"));

    // Já existe: falha (1), nada muda; o caminho pode vir com ou sem .md.
    let antes = retrato(cenario.raiz());
    for caminho in ["Ideias/Primeira", "Ideias/Primeira.md", "Inicio"] {
        let saida = cenario.nota(&["criar", caminho, "--texto", "outro"]);
        assert_eq!(saida.codigo, 1, "{caminho}");
        assert!(saida.stderr.contains("já existe"), "{}", saida.stderr);
        assert!(saida.stdout.is_empty());
    }
    assert_eq!(
        diferencas(&antes, &retrato(cenario.raiz())),
        Vec::<String>::new()
    );
    assert!(cenario.sobras().is_empty(), "{:?}", cenario.sobras());
}

#[test]
fn editar_com_a_versao_certa_grava_e_com_a_velha_sai_com_3_sem_gravar() {
    let cenario = Cenario::novo();
    let lida = cenario
        .nota(&["ler", "projetos/Projeto Alfa", "--json"])
        .json();
    let v1 = lida["versao"].as_str().unwrap().to_owned();
    let texto = lida["texto"].as_str().unwrap().replace("sexta", "segunda");

    let saida = cenario.nota(&[
        "editar",
        "projetos/Projeto Alfa",
        "--versao",
        &v1,
        "--texto",
        &texto,
        "--json",
    ]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let json = saida.json();
    assert_eq!(json["caminho"], "projetos/Projeto Alfa.md");
    assert_eq!(json["criada"], false);
    assert_eq!(cenario.bytes("projetos/Projeto Alfa.md"), texto.as_bytes());
    assert_eq!(json["versao"], sha256_hex(texto.as_bytes()));

    // A mesma versão velha de novo: conflito (3), a versão atual vem na saída e nada é gravado.
    let depois = cenario.bytes("projetos/Projeto Alfa.md");
    let saida = cenario.nota(&[
        "editar",
        "projetos/Projeto Alfa",
        "--versao",
        &v1,
        "--texto",
        "texto perdido",
        "--json",
    ]);
    assert_eq!(saida.codigo, 3, "{}", saida.stderr);
    let json = saida.json();
    assert_eq!(json["conflito"], true);
    assert_eq!(json["versao_atual"], sha256_hex(&depois));
    assert!(
        saida.stderr.to_lowercase().contains("conflito"),
        "{}",
        saida.stderr
    );
    assert!(
        saida.stderr.contains(&sha256_hex(&depois)),
        "{}",
        saida.stderr
    );
    assert_eq!(cenario.bytes("projetos/Projeto Alfa.md"), depois);

    // Sem --json o conflito também sai com 3 e diz a versão atual no stderr.
    let saida = cenario.nota(&[
        "editar",
        "projetos/Projeto Alfa",
        "--versao",
        &v1,
        "--texto",
        "x",
    ]);
    assert_eq!(saida.codigo, 3);
    assert!(saida.stdout.is_empty(), "{}", saida.stdout);
    assert!(
        saida.stderr.contains(&sha256_hex(&depois)),
        "{}",
        saida.stderr
    );

    // Texto pelo stdin; uma nota que não existe não é criada (1); sem --versao é uso errado (2).
    let versao = sha256_hex(&depois);
    let saida = cenario.nota_com_stdin(
        &["editar", "projetos/Projeto Alfa", "--versao", &versao],
        "pelo stdin\n".as_bytes(),
    );
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(cenario.bytes("projetos/Projeto Alfa.md"), b"pelo stdin\n");
    let saida = cenario.nota(&["editar", "Fantasma", "--versao", &versao, "--texto", "x"]);
    assert_eq!(saida.codigo, 1);
    assert!(!cenario.raiz().join("Fantasma.md").exists());
    let saida = cenario.nota(&["editar", "Inicio", "--texto", "x"]);
    assert_eq!(saida.codigo, 2, "{}", saida.stderr);
    assert!(saida.stderr.contains("--versao"), "{}", saida.stderr);
    assert!(cenario.sobras().is_empty(), "{:?}", cenario.sobras());
}

#[test]
fn acrescentar_cria_e_depois_acrescenta_com_quebra_de_linha() {
    let cenario = Cenario::novo();
    let saida = cenario.nota(&["acrescentar", "Captura/Dia", "--texto", "- um", "--json"]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(saida.json()["criada"], true);
    assert_eq!(cenario.bytes("Captura/Dia.md"), b"- um");

    let saida = cenario.nota(&[
        "acrescentar",
        "Captura/Dia",
        "--texto",
        "- dois\n",
        "--json",
    ]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    let json = saida.json();
    assert_eq!(json["criada"], false);
    assert_eq!(cenario.bytes("Captura/Dia.md"), b"- um\n- dois\n");
    assert_eq!(json["versao"], sha256_hex(b"- um\n- dois\n"));

    let saida = cenario.nota_com_stdin(&["acrescentar", "Captura/Dia"], "- três\n".as_bytes());
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(
        cenario.bytes("Captura/Dia.md"),
        b"- um\n- dois\n- tr\xc3\xaas\n"
    );
    assert!(cenario.sobras().is_empty(), "{:?}", cenario.sobras());
}

#[test]
fn a_escrita_preserva_o_crlf_do_arquivo() {
    let cenario = Cenario::novo();
    let lida = cenario.nota(&["ler", "Cafeteira", "--json"]).json();
    let saida = cenario.nota(&[
        "editar",
        "Cafeteira",
        "--versao",
        lida["versao"].as_str().unwrap(),
        "--texto",
        "# Cafeteira\n\nSó LF vindo do modelo.\n",
    ]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(
        cenario.bytes("Cafeteira.md"),
        "# Cafeteira\r\n\r\nSó LF vindo do modelo.\r\n".as_bytes()
    );
    fs::write(cenario.raiz().join("Win.md"), "um\r\ndois").unwrap();
    let saida = cenario.nota(&["acrescentar", "Win", "--texto", "três\n"]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(cenario.bytes("Win.md"), "um\r\ndois\r\ntrês\r\n".as_bytes());
    // Nota LF continua LF.
    fs::write(cenario.raiz().join("Unix.md"), "um\n").unwrap();
    cenario.nota(&["acrescentar", "Unix", "--texto", "dois\r\n"]);
    assert_eq!(cenario.bytes("Unix.md"), b"um\ndois\n");
}

#[test]
fn a_escrita_recusa_caminho_fora_do_cofre_pasta_oculta_e_outra_extensao() {
    let cenario = Cenario::novo();
    let antes = retrato(cenario.raiz());
    let fora = cenario.raiz().parent().unwrap().to_path_buf();
    let versao = sha256_hex(&cenario.bytes("Inicio.md"));
    for caminho in [
        "../fora.md",
        "a/../../fora.md",
        "/tmp/fora.md",
        "\\fora.md",
        "C:/fora.md",
        "\\\\servidor\\pasta\\fora.md",
        ".obsidian/x.md",
        ".trash/x.md",
        ".git/x.md",
        "pasta/.oculta/x.md",
        "x.txt",
        "dados.json",
    ] {
        for args in [
            vec!["criar", caminho, "--texto", "x"],
            vec!["acrescentar", caminho, "--texto", "x"],
            vec![
                "editar",
                caminho,
                "--versao",
                versao.as_str(),
                "--texto",
                "x",
            ],
        ] {
            let saida = cenario.nota(&args);
            assert_eq!(saida.codigo, 2, "{args:?}: {}", saida.stderr);
            assert!(saida.stdout.is_empty(), "{args:?}");
            assert!(!saida.stderr.trim().is_empty(), "{args:?}");
        }
    }
    assert_eq!(
        diferencas(&antes, &retrato(cenario.raiz())),
        Vec::<String>::new()
    );
    assert!(!fora.join("fora.md").exists());
    assert!(cenario.sobras().is_empty(), "{:?}", cenario.sobras());
    // Sem extensão ganha .md.
    let saida = cenario.nota(&["criar", "sem extensao", "--texto", "x"]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert!(cenario.raiz().join("sem extensao.md").is_file());
}

#[test]
fn o_texto_acima_de_1_mb_e_recusado_e_1_mb_exato_passa() {
    let cenario = Cenario::novo();
    let um_mb = 1024 * 1024;
    let demais = vec![b'a'; um_mb + 1];
    for args in [
        vec!["criar", "Grande"],
        vec!["acrescentar", "Inicio"],
        vec!["editar", "Inicio", "--versao", "0000"],
    ] {
        let antes = retrato(cenario.raiz());
        let saida = cenario.nota_com_stdin(&args, &demais);
        assert_eq!(saida.codigo, 2, "{args:?}: {}", saida.stderr);
        assert!(saida.stderr.contains("1 MB"), "{}", saida.stderr);
        assert_eq!(
            diferencas(&antes, &retrato(cenario.raiz())),
            Vec::<String>::new()
        );
    }
    assert!(!cenario.raiz().join("Grande.md").exists());
    // Exatamente 1 MB cabe.
    let saida = cenario.nota_com_stdin(&["criar", "Cabe"], &vec![b'a'; um_mb]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(cenario.bytes("Cabe.md").len(), um_mb);
    assert!(cenario.sobras().is_empty(), "{:?}", cenario.sobras());
}

#[test]
fn as_opcoes_da_escrita_so_valem_nos_comandos_dela() {
    let cenario = Cenario::novo();
    for args in [
        &["ler", "Inicio", "--texto", "x"][..],
        &["buscar", "x", "--versao", "y"][..],
        &["listar", "--texto", "x"][..],
        &["criar", "Nova", "--texto", "x", "--versao", "y"][..],
        &["acrescentar", "Inicio", "--texto", "x", "--versao", "y"][..],
        &["criar", "Nova", "--escrita"][..],
        &["criar"][..],
        &["editar", "--versao", "y"][..],
        &["criar", "Nova", "--limite", "3"][..],
        &["criar", "Nova", "--texto"][..],
    ] {
        let saida = cenario.nota(args);
        assert_eq!(saida.codigo, 2, "{args:?}: {}", saida.stderr);
    }
    assert!(!cenario.raiz().join("Nova.md").exists());
    // O stdin vazio com --texto ausente cria uma nota vazia; com texto vazio no acrescentar não muda nada.
    let saida = cenario.nota_com_stdin(&["criar", "Em branco"], b"");
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(cenario.bytes("Em branco.md"), b"");
    let antes = cenario.bytes("Inicio.md");
    let saida = cenario.nota(&["acrescentar", "Inicio", "--texto", ""]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(cenario.bytes("Inicio.md"), antes);
}

#[test]
fn a_ajuda_ensina_a_escrita_o_token_com_escrita_e_o_codigo_3() {
    let cenario = Cenario::novo();
    let mut comando = cenario.comando();
    comando.arg("--ajuda");
    let saida = executar(comando);
    for palavra in [
        "criar",
        "editar",
        "acrescentar",
        "--versao",
        "--texto",
        "--escrita",
        "3 conflito",
    ] {
        assert!(saida.stdout.contains(palavra), "falta {palavra:?} na ajuda");
    }
}
