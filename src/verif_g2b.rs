//! Verificador: a chave de busca guardada por nota acompanha cada mudança do índice.

use crate::{index_photo::IndexPhoto, vault::Vault};
use std::{fs, path::Path};

const CONSULTAS: [&str; 22] = [
    "velho",
    "novo",
    "path:velho",
    "path:novo",
    "path:pasta",
    "path:outra",
    "path:destino",
    "path:excalidraw",
    "file:velho",
    "file:novo",
    "content:velho",
    "content:novo",
    "digitado",
    "externo",
    "strokecolor",
    "compras",
    "path:ação",
    "ação",
    "content:pasta",
    "apelido",
    "path:copia",
    "path:\"pasta 1\"",
];

/// Cada consulta no índice vivo dá o mesmo que num cofre recém-aberto do mesmo disco.
fn confere(cofre: &Vault, passo: &str) {
    let novo = Vault::open_with_photo(&cofre.root, IndexPhoto::Off).unwrap();
    for consulta in CONSULTAS {
        let achadas = |cofre: &Vault| {
            let mut caminhos: Vec<String> = cofre
                .query(consulta)
                .unwrap()
                .iter()
                .map(|nota| crate::paths::slashed(&nota.path))
                .collect();
            caminhos.sort();
            caminhos
        };
        assert_eq!(achadas(cofre), achadas(&novo), "{passo}: {consulta}");
    }
}

#[test]
fn verif_a_busca_depois_de_cada_operacao_e_igual_a_de_um_cofre_novo() {
    let temporario = tempfile::tempdir().unwrap();
    let raiz = temporario.path().canonicalize().unwrap();
    let grava = |nome: &str, texto: &str| {
        let caminho = raiz.join(nome);
        fs::create_dir_all(caminho.parent().unwrap()).unwrap();
        fs::write(caminho, texto).unwrap();
    };
    let amostra = include_str!("../tests/fixtures/excalidraw/minimo-json.excalidraw.md");
    let corpo = &amostra[amostra.find("# Excalidraw Data").unwrap()..];
    grava("Velho.md", "conteudo velho\n");
    grava("Liga.md", "ver [[Velho]] e [[Plano]]\n");
    grava("Plano.md", corpo);
    grava(
        "Pasta/Dentro Ação.md",
        "---\naliases: [apelido]\n---\nação\n",
    );
    let mut cofre = Vault::open_with_photo(&raiz, IndexPhoto::Off).unwrap();
    confere(&cofre, "aberto");

    let plano = cofre
        .plan_rename(Path::new("Velho.md"), Path::new("Novo.md"))
        .unwrap();
    cofre.rename_note(plano).unwrap();
    confere(&cofre, "renomear nota");

    for (de, para) in [
        ("Plano.md", "Plano.excalidraw.md"),
        ("Plano.excalidraw.md", "Plano.md"),
        ("Pasta", "Outra"),
    ] {
        let plano = cofre.plan_rename(Path::new(de), Path::new(para)).unwrap();
        cofre.rename_note(plano).unwrap();
        confere(&cofre, para);
    }

    // O renomear em segundo plano: uma cópia faz no disco, o cofre da tela adota.
    let mut copia = cofre.clone();
    let plano = copia
        .plan_rename(Path::new("Novo.md"), Path::new("Velho.md"))
        .unwrap();
    let atualizacoes = copia.begin_rename(plano).unwrap();
    let reescritas = atualizacoes.notes();
    copia.finish_link_updates(atualizacoes);
    cofre.adopt_rename(
        Path::new("Novo.md"),
        Path::new("Velho.md"),
        &copia,
        &reescritas,
    );
    confere(&cofre, "adotar o renomear");

    let movido = cofre
        .begin_move_file(Path::new("Velho.md"), Path::new("Destino"), true)
        .unwrap()
        .unwrap();
    cofre.finish_link_updates(movido);
    confere(&cofre, "mover nota");

    let movidos = cofre
        .begin_move_entries(&["Outra".into()], Path::new("Destino"), false)
        .unwrap()
        .unwrap();
    cofre.finish_link_updates(movidos.updates);
    confere(&cofre, "mover pasta");

    let mut documento = cofre.read(Path::new("Liga.md")).unwrap();
    documento.text = "digitado agora\n".into();
    cofre.save(&mut documento).unwrap();
    confere(&cofre, "salvar");

    fs::write(raiz.join("Liga.md"), "mudado por fora, externo\n").unwrap();
    cofre.refresh_changed(&["Liga.md".into()]).unwrap();
    confere(&cofre, "recarregar");

    #[cfg(target_os = "linux")]
    {
        cofre.duplicate_folder(Path::new("Destino")).unwrap();
        confere(&cofre, "copiar pasta");
    }
    cofre.duplicate_file(Path::new("Liga.md")).unwrap();
    confere(&cofre, "copiar nota");

    // A foto do índice carregada do disco não traz chave velha.
    let fora = tempfile::tempdir().unwrap();
    let foto = fora.path().join("indice.photo");
    for passo in ["grava a foto", "lê a foto"] {
        std::thread::sleep(std::time::Duration::from_millis(2500));
        let da_foto = Vault::open_with_photo(&raiz, IndexPhoto::At(foto.clone())).unwrap();
        confere(&da_foto, passo);
    }
}
