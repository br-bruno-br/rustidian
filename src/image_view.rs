use eframe::egui::{self, Align, Layout, ScrollArea, Vec2};
use rustidian::tab::ImageScale;
use std::path::Path;

pub fn show(ui: &mut egui::Ui, absolute: &Path, id: egui::Id, scale: ImageScale) {
    let available = ui.available_size().max(Vec2::splat(1.0));
    let image = egui::Image::new(format!("file://{}", absolute.display()));
    let natural = match image.load_for_size(ui.ctx(), available) {
        Ok(poll) => match poll.size() {
            Some(size) => size,
            None => {
                ui.centered_and_justified(|ui| {
                    ui.spinner();
                });
                return;
            }
        },
        Err(error) => {
            ui.centered_and_justified(|ui| {
                ui.label(format!("Não foi possível abrir a imagem: {error}"));
            });
            return;
        }
    };
    let factor = match scale {
        ImageScale::Fit => (available.x / natural.x)
            .min(available.y / natural.y)
            .min(1.0),
        ImageScale::Actual => 1.0,
    };
    let size = natural * factor;
    let canvas = available.max(size);
    ScrollArea::both()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_min_size(canvas);
            ui.set_width(canvas.x);
            ui.add_space(((canvas.y - size.y) * 0.5).max(0.0));
            ui.with_layout(Layout::top_down(Align::Center), |ui| {
                let response = ui.add(image.fit_to_exact_size(size));
                crate::ui_probe::record(ui.ctx(), "attachment-image", response.rect);
            });
        });
}

#[cfg(test)]
mod tests {
    use eframe::egui::{self, load};
    use std::sync::Arc;

    /// Entrega uma imagem pronta, sem arquivo nem decodificador.
    struct Larga;

    impl load::ImageLoader for Larga {
        fn id(&self) -> &'static str {
            "rustidian::image_view::tests::Larga"
        }

        fn load(&self, _: &egui::Context, _: &str, _: load::SizeHint) -> load::ImageLoadResult {
            Ok(load::ImagePoll::Ready {
                image: Arc::new(egui::ColorImage::filled([3000, 600], egui::Color32::RED)),
            })
        }

        fn forget(&self, _: &str) {}

        fn forget_all(&self) {}

        fn byte_size(&self) -> usize {
            0
        }
    }

    #[test]
    fn imagem_maior_que_a_textura_e_reduzida_e_ocupa_o_mesmo_espaco() {
        let ctx = egui::Context::default();
        ctx.add_image_loader(Arc::new(Larga));
        // 1024 é o menor lado que o atlas de fontes do egui aceita.
        let input = egui::RawInput {
            max_texture_side: Some(1024),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |_| {});
        output.textures_delta.clear();

        let poll = ctx
            .try_load_texture(
                "teste://larga",
                egui::TextureOptions::default(),
                load::SizeHint::default(),
            )
            .unwrap();
        let load::TexturePoll::Ready { texture } = poll else {
            panic!("a imagem deveria estar pronta");
        };

        assert_eq!(texture.size, egui::vec2(3000.0, 600.0));
        let enviada = ctx.tex_manager().read().meta(texture.id).unwrap().size;
        assert_eq!(enviada, [1024, 204]);
        // As texturas pendentes saem num quadro e são descartadas, como nos outros testes.
        ctx.forget_all_images();
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
        output.textures_delta.clear();
    }
}
