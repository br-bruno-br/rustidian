//! Leitura dos argumentos do `nota`, à mão (sem crate de CLI): o subcomando, o texto livre e
//! as opções, que podem vir em qualquer posição.

/// Texto de ajuda do `nota --ajuda`.
pub const AJUDA: &str = "\
nota: lê um cofre de notas em pasta (compatível com o Obsidian), sem tela e sem escrever nada.

Uso: nota <comando> [texto...] [opções]

Comandos:
  buscar <texto>       busca no cofre inteiro, com a linguagem de busca do app
                       (tag:, path:, file:, content:, line:, [propriedade:valor], OR, -, parênteses, /regex/);
                       mostra caminho, linha e trecho
  ler <nota>           imprime a nota; <nota> é o caminho (com ou sem .md) ou o nome, como um [[link]]
  listar               lista as notas (filtros: --pasta, --tag)
  backlinks <nota>     quem linka para a nota, com a linha
  mencoes <nota>       menções sem link ao título ou apelido da nota
  consulta <expressão> as notas que casam com a expressão (a mesma linguagem de buscar)

Opções:
  --cofre <pasta>      a pasta do cofre (ou a variável de ambiente NOTA_COFRE)
  --json               saída em JSON (uma lista; ler devolve um objeto)
  --limite <N>         no máximo N resultados (buscar usa 50 se não houver)
  --pasta <P>          listar: só as notas dessa pasta do cofre
  --tag <T>            listar: só as notas com essa tag (a tag pai inclui as filhas)
  --sem-foto           não lê nem grava a foto do índice
  --verboso            mostra no stderr o que o índice fez (notas lidas e reaproveitadas)
  -h, --ajuda          esta ajuda

Saída: 0 deu certo; 1 nada encontrado ou nota inexistente; 2 uso errado.
O índice fica na pasta de estado do app (a \"foto do índice\"), nunca dentro do cofre.
";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comando {
    Buscar,
    Ler,
    Listar,
    Backlinks,
    Mencoes,
    Consulta,
}

impl Comando {
    fn de(nome: &str) -> Option<Self> {
        Some(match nome {
            "buscar" => Self::Buscar,
            "ler" => Self::Ler,
            "listar" => Self::Listar,
            "backlinks" => Self::Backlinks,
            "mencoes" | "menções" => Self::Mencoes,
            "consulta" => Self::Consulta,
            _ => return None,
        })
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Opcoes {
    pub cofre: Option<String>,
    pub json: bool,
    pub limite: Option<usize>,
    pub pasta: Option<String>,
    pub tag: Option<String>,
    pub sem_foto: bool,
    pub verboso: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Pedido {
    Ajuda,
    Executar {
        comando: Comando,
        /// Os argumentos que não são opções, juntados com espaço: `nota ler Projeto Alfa`.
        texto: String,
        opcoes: Opcoes,
    },
}

/// Lê os argumentos (sem o nome do programa). O erro é a mensagem do uso errado.
pub fn interpretar(args: &[String]) -> Result<Pedido, String> {
    let mut opcoes = Opcoes::default();
    let mut posicionais: Vec<&str> = Vec::new();
    let mut ajuda = false;
    let mut resto = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if resto || (!arg.starts_with("--") && arg != "-h") {
            posicionais.push(arg);
            continue;
        }
        if arg == "--" {
            resto = true;
            continue;
        }
        if arg == "-h" {
            ajuda = true;
            continue;
        }
        let (nome, junto) = match arg.split_once('=') {
            Some((nome, valor)) => (nome, Some(valor.to_owned())),
            None => (arg.as_str(), None),
        };
        let mut valor = |nome: &str| -> Result<String, String> {
            junto
                .clone()
                .or_else(|| iter.next().cloned())
                .ok_or_else(|| format!("A opção {nome} precisa de um valor."))
        };
        match nome {
            "--ajuda" | "--help" => ajuda = true,
            "--json" => opcoes.json = true,
            "--sem-foto" => opcoes.sem_foto = true,
            "--verboso" => opcoes.verboso = true,
            "--cofre" => opcoes.cofre = Some(valor(nome)?),
            "--pasta" => opcoes.pasta = Some(valor(nome)?),
            "--tag" => opcoes.tag = Some(valor(nome)?),
            "--limite" => {
                let texto = valor(nome)?;
                opcoes.limite = match texto.parse::<usize>() {
                    Ok(limite) if limite > 0 => Some(limite),
                    _ => {
                        return Err(format!(
                            "--limite pede um número inteiro maior que zero, não \"{texto}\"."
                        ));
                    }
                };
            }
            _ => return Err(format!("Opção desconhecida: {nome}.")),
        }
    }
    if ajuda {
        return Ok(Pedido::Ajuda);
    }
    let Some((&nome, texto)) = posicionais.split_first() else {
        return Err("Faltou o comando.".into());
    };
    let comando = Comando::de(nome).ok_or_else(|| format!("Comando desconhecido: {nome}."))?;
    let texto = texto.join(" ").trim().to_owned();
    if comando == Comando::Listar {
        if !texto.is_empty() {
            return Err("O comando listar não recebe texto; use --pasta e --tag.".into());
        }
    } else if texto.is_empty() {
        return Err(format!("O comando {nome} precisa de um texto."));
    }
    if comando != Comando::Listar && (opcoes.pasta.is_some() || opcoes.tag.is_some()) {
        return Err("--pasta e --tag só valem para o comando listar.".into());
    }
    if comando == Comando::Ler && opcoes.limite.is_some() {
        return Err("--limite não vale para o comando ler.".into());
    }
    Ok(Pedido::Executar {
        comando,
        texto,
        opcoes,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn args(texto: &str) -> Vec<String> {
        texto.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn opcoes_podem_vir_em_qualquer_posicao_e_o_texto_se_junta() {
        let Ok(Pedido::Executar {
            comando,
            texto,
            opcoes,
        }) = interpretar(&args("--json buscar café forte --limite=3 --cofre /c"))
        else {
            panic!("deveria interpretar");
        };
        assert_eq!(comando, Comando::Buscar);
        assert_eq!(texto, "café forte");
        assert_eq!(opcoes.limite, Some(3));
        assert_eq!(opcoes.cofre.as_deref(), Some("/c"));
        assert!(opcoes.json);
    }

    #[test]
    fn um_hifen_na_frente_e_negacao_e_dois_sao_opcao() {
        let Ok(Pedido::Executar { texto, .. }) = interpretar(&args("consulta tag:a -file:b"))
        else {
            panic!("deveria interpretar");
        };
        assert_eq!(texto, "tag:a -file:b");
        assert!(interpretar(&args("consulta --nao-existe")).is_err());
        // Depois de `--` tudo é texto.
        let Ok(Pedido::Executar { texto, .. }) = interpretar(&args("buscar -- --json")) else {
            panic!("deveria interpretar");
        };
        assert_eq!(texto, "--json");
    }

    #[test]
    fn uso_errado_vira_mensagem() {
        for ruim in [
            "",
            "voar",
            "buscar",
            "listar x",
            "ler x --limite 2",
            "buscar x --pasta p",
            "buscar x --limite 0",
            "buscar x --limite -1",
            "buscar x --cofre",
        ] {
            assert!(interpretar(&args(ruim)).is_err(), "{ruim:?}");
        }
        assert_eq!(interpretar(&args("listar --ajuda")), Ok(Pedido::Ajuda));
        assert_eq!(interpretar(&args("-h")), Ok(Pedido::Ajuda));
    }
}
