use eframe::egui::{self, FontId, RichText, TextEdit};
use rustidian::{metadata, tab::Tab};
use serde_yaml_ng::{Mapping, Value};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    List,
    Number,
    Checkbox,
    Other,
}
impl Kind {
    fn icon(self, name: &str) -> crate::theme::Icon {
        use crate::theme::Icon;
        if name.eq_ignore_ascii_case("aliases") {
            return Icon::PropertyAliases;
        }
        if name.eq_ignore_ascii_case("tags") {
            return Icon::PropertyTags;
        }
        match self {
            Self::Text | Self::Other => Icon::PropertyText,
            Self::List => Icon::PropertyList,
            Self::Number => Icon::PropertyNumber,
            Self::Checkbox => Icon::PropertyCheckbox,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Text => "Texto",
            Self::List => "Lista",
            Self::Number => "Número",
            Self::Checkbox => "Caixa de seleção",
            Self::Other => "Código-fonte",
        }
    }
}
struct Field {
    name: String,
    kind: Kind,
    text: String,
    items: Vec<String>,
    new_item: String,
    checked: bool,
    editing: Editing,
    /// O valor de antes de trocar o tipo: voltar ao tipo dele o devolve inteiro. Some quando o
    /// usuário edita o valor.
    original: Option<Original>,
}

struct Original {
    kind: Kind,
    text: String,
    items: Vec<String>,
    checked: bool,
}

/// O que está em edição na propriedade: enquanto isso, um link aparece como texto.
#[derive(Default)]
struct Editing {
    /// O valor (0) ou o item da lista com o foco.
    item: Option<usize>,
    /// O botão de editar pede o foco para o campo no quadro seguinte.
    focus: bool,
    /// O campo de item novo da lista tem o foco e está vazio.
    empty_entry: bool,
}
impl Field {
    fn new(name: String, value: &Value) -> Self {
        let is_string_list = value
            .as_sequence()
            .is_some_and(|values| values.iter().all(|value| value.as_str().is_some()));
        let kind = if value.is_bool() {
            Kind::Checkbox
        } else if value.is_number() {
            Kind::Number
        } else if is_string_list
            || matches!(name.as_str(), "aliases" | "tags" | "cssclasses")
                && (value.is_null() || value.is_string())
        {
            Kind::List
        } else if value.is_string() || value.is_null() {
            Kind::Text
        } else {
            Kind::Other
        };
        Self {
            name,
            kind,
            text: value.as_str().map(str::to_owned).unwrap_or_else(|| {
                if value.is_null() {
                    String::new()
                } else {
                    serde_yaml_ng::to_string(value)
                        .unwrap_or_default()
                        .trim()
                        .to_owned()
                }
            }),
            items: if let Some(values) = value.as_sequence() {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            } else {
                value
                    .as_str()
                    .map(|value| vec![value.into()])
                    .unwrap_or_default()
            },
            new_item: String::new(),
            checked: value.as_bool().unwrap_or(false),
            editing: Editing::default(),
            original: None,
        }
    }

    /// Troca o tipo, sempre a partir do valor original: passar por "Caixa de seleção" ou "Número"
    /// e voltar não perde o texto nem a lista.
    fn change_kind(&mut self, kind: Kind) {
        let original = self.original.get_or_insert_with(|| Original {
            kind: self.kind,
            text: self.text.clone(),
            items: self.items.clone(),
            checked: self.checked,
        });
        self.kind = kind;
        self.text = match original.kind {
            Kind::Checkbox => original.checked.to_string(),
            Kind::List if kind != Kind::List => original.items.join(", "),
            _ => original.text.clone(),
        };
        self.items = if original.kind == Kind::List {
            original.items.clone()
        } else if self.text.is_empty() {
            Vec::new()
        } else {
            vec![self.text.clone()]
        };
        self.checked = original.checked;
        self.editing = Editing::default();
    }

    fn value(&self) -> Result<Value, String> {
        match self.kind {
            Kind::Text => Ok(Value::String(self.text.clone())),
            Kind::Checkbox => Ok(Value::Bool(self.checked)),
            Kind::List => Ok(Value::Sequence(
                self.items.iter().cloned().map(Value::String).collect(),
            )),
            Kind::Number => match serde_yaml_ng::from_str(&self.text) {
                Ok(value @ Value::Number(_)) => Ok(value),
                _ => Err(format!("{} precisa de um número.", self.name)),
            },
            Kind::Other => Err("Edite esta propriedade no modo código-fonte.".into()),
        }
    }
}

/// O alvo, quando o valor é exatamente um `[[link]]` (com apelido ou `#Título`).
fn link_target(value: &str) -> Option<String> {
    if !value.starts_with("[[") {
        return None;
    }
    let mut spans = rustidian::vault::wiki_spans(value).into_iter();
    let (span, target) = spans.next()?;
    (span == (0..value.len())).then_some(target)
}

fn link_label(target: &str) -> &str {
    target
        .split_once('|')
        .map(|(_, alias)| alias)
        .filter(|alias| !alias.is_empty())
        .unwrap_or(target)
}

/// O link clicável e, ao lado, o botão de editar; o booleano diz que o botão foi clicado.
fn link_value(ui: &mut egui::Ui, target: &str) -> (egui::Response, bool) {
    let size = crate::theme::document_size(ui, 18.0);
    let link = ui.link(RichText::new(link_label(target)).size(size));
    ui.spacing_mut().button_padding = egui::vec2(2.0, 0.0);
    let tip = rustidian::i18n::t("Edit property link");
    let image = crate::theme::icon_image(crate::theme::Icon::Edit, ui.visuals().weak_text_color())
        .fit_to_exact_size(egui::vec2(14.0, 14.0));
    let edit = ui
        .add(egui::Button::image(image).frame_when_inactive(false))
        .on_hover_text(tip);
    let enabled = ui.is_enabled();
    edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
    (link, edit.clicked())
}

/// O valor de texto ou número: o link ou o campo. Devolve também o alvo do link clicado.
fn text_value(
    ui: &mut egui::Ui,
    text: &mut String,
    salt: (&PathBuf, &str),
    editing: &mut Editing,
    kind: Kind,
    width: f32,
) -> (egui::Response, Option<String>) {
    if kind == Kind::Text
        && editing.item.is_none()
        && let Some(target) = link_target(text)
    {
        let (response, edit) = link_value(ui, &target);
        if edit {
            editing.item = Some(0);
            editing.focus = true;
        }
        let follow = crate::theme::link_clicked(&response).then_some(target);
        return (response, follow);
    }
    let response = ui.add(
        TextEdit::singleline(text)
            .id_salt(salt)
            .font(FontId::proportional(crate::theme::document_size(ui, 18.0)))
            .frame(egui::Frame::NONE)
            .desired_width(width)
            .margin(egui::Margin::symmetric(4, 0))
            .hint_text(if kind == Kind::Number {
                "Número"
            } else {
                "Vazio"
            }),
    );
    if std::mem::take(&mut editing.focus) {
        response.request_focus();
    }
    editing.item = ui
        .memory(|memory| memory.has_focus(response.id))
        .then_some(0);
    (response, None)
}

/// Um item da lista (o último campo do `salt` é a posição): o link ou o campo de texto.
/// Devolve também o alvo do link clicado.
fn list_item(
    ui: &mut egui::Ui,
    value: &mut String,
    salt: (&PathBuf, &str, usize),
    editing: &mut Editing,
    tags: bool,
    max_width: f32,
) -> (egui::Response, Option<String>) {
    let index = salt.2;
    if editing.item != Some(index)
        && let Some(target) = link_target(value)
    {
        let (response, edit) = link_value(ui, &target);
        if edit {
            editing.item = Some(index);
            editing.focus = true;
        }
        let follow = crate::theme::link_clicked(&response).then_some(target);
        return (response, follow);
    }
    let font = FontId::proportional(crate::theme::document_size(ui, 18.0));
    let color = ui.visuals().text_color();
    let width = ui
        .fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(value.clone(), font.clone(), color)
                .size()
                .x
                + 4.0
        })
        .clamp(24.0, max_width.max(24.0));
    let mut input = TextEdit::singleline(value)
        .id_salt(salt)
        .font(font)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::symmetric(2, 0))
        .desired_width(width);
    if tags {
        input = input.text_color(crate::theme::accent(ui));
    }
    let text = ui.add(input);
    if editing.item == Some(index) && std::mem::take(&mut editing.focus) {
        text.request_focus();
    }
    // Com o foco pedido para outro item, este não o retoma.
    if !editing.focus && ui.memory(|memory| memory.has_focus(text.id)) {
        editing.item = Some(index);
    } else if editing.item == Some(index) {
        editing.item = None;
    }
    (text, None)
}

fn fields_of(values: &Mapping) -> Vec<Field> {
    values
        .iter()
        .filter_map(|(name, value)| name.as_str().map(|name| Field::new(name.into(), value)))
        .collect()
}

#[derive(Default)]
pub struct Properties {
    path: PathBuf,
    header: String,
    fields: Vec<Field>,
    error: Option<String>,
    /// A propriedade cuja digitação ainda é um passo só do desfazer.
    typing: Option<String>,
    /// O último quadro em que os campos foram desenhados.
    drawn: u64,
    /// Link clicado neste quadro; o app o segue como um link do corpo da nota.
    pub follow: Option<String>,
}

impl Properties {
    /// O foco está num valor deste painel: o Ctrl+Z é da nota, não do campo.
    /// Recolhido ou fora da tela, nenhum valor tem o foco.
    pub fn editing(&self, ctx: &egui::Context) -> bool {
        ctx.cumulative_frame_nr() <= self.drawn + 1
            && self
                .fields
                .iter()
                .any(|field| field.editing.item.is_some() || field.editing.empty_entry)
    }

    /// Returns true when the user requests another property. `root`: o cofre, dono do desfazer.
    pub fn show(&mut self, ui: &mut egui::Ui, tab: &mut Tab, root: Option<&Path>) -> bool {
        ui.scope(|ui| {
            crate::theme::interface_style(ui);
            self.show_contents(ui, tab, root)
        })
        .inner
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, tab: &mut Tab, root: Option<&Path>) -> bool {
        let parsed = match metadata::frontmatter(&tab.document.text) {
            Ok(Some(parsed)) => parsed,
            Ok(None) => return false,
            Err(error) => {
                ui.colored_label(
                    egui::Color32::from_rgb(220, 135, 110),
                    RichText::new(error).size(13.0),
                );
                return false;
            }
        };
        let header = &tab.document.text[parsed.range];
        if self.path != tab.document.path || self.header != header {
            self.path = tab.document.path.clone();
            self.header = header.into();
            self.error = None;
            self.typing = None;
            self.fields = fields_of(&parsed.values);
        }
        if !self.editing(ui.ctx()) {
            self.typing = None;
        }
        let open_id = ui.scope_id().with(("properties-open", &tab.document.path));
        let mut open = ui
            .ctx()
            .data_mut(|data| data.get_temp::<bool>(open_id).unwrap_or(true));
        ui.add_space(12.0);
        let heading = ui
            .scope(|ui| {
                ui.spacing_mut().button_padding = egui::Vec2::ZERO;
                ui.add(egui::Button::new(RichText::new("Propriedades")).frame_when_inactive(false))
            })
            .inner;
        crate::ui_probe::record(ui.ctx(), "properties:toggle", heading.rect);
        if heading.clicked() {
            open = !open;
            ui.ctx().data_mut(|data| data.insert_temp(open_id, open));
        }
        if !open {
            ui.add_space(16.0);
            return false;
        }
        ui.add_space(14.0);
        self.drawn = ui.ctx().cumulative_frame_nr();
        let mut changed = None;
        let mut removed = None;
        let value_width = (ui.available_width() - 166.0).max(120.0);
        egui::Grid::new(ui.scope_id().with(("properties", &tab.document.path)))
            .num_columns(3)
            .min_col_width(0.0)
            .spacing(egui::vec2(4.0, 2.0))
            .min_row_height(33.5)
            .show(ui, |ui| {
                for field in &mut self.fields {
                    let mut kind = field.kind;
                    // The grid centres each cell in its row; a tall row (wrapped tags) would
                    // leave a free-height icon cell at the top, so the icon takes the same
                    // fixed, centred 33.5 px cell as the name beside it.
                    let type_button = ui
                        .allocate_ui_with_layout(
                            egui::vec2(24.0, 33.5),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.spacing_mut().button_padding = egui::vec2(2.0, 6.75);
                                ui.spacing_mut().interact_size.x = 0.0;
                                ui.visuals_mut().widgets.inactive.weak_bg_fill =
                                    egui::Color32::TRANSPARENT;
                                let image = crate::theme::icon_image(
                                    kind.icon(&field.name),
                                    ui.visuals().weak_text_color(),
                                );
                                ui.menu_image_button(image, |ui| {
                                    for candidate in
                                        [Kind::Text, Kind::List, Kind::Number, Kind::Checkbox]
                                    {
                                        ui.selectable_value(&mut kind, candidate, candidate.name());
                                    }
                                    if ui.button("Remover propriedade").clicked() {
                                        removed = Some(field.name.clone());
                                    }
                                })
                            },
                        )
                        .inner;
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("property:{}:type", field.name),
                        type_button.response.rect,
                    );
                    type_button
                        .response
                        .on_hover_text(format!("Tipo: {}", kind.name()));
                    let label = ui.allocate_ui_with_layout(
                        egui::vec2(136.0, 33.5),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_width(136.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&field.name)
                                        .size(crate::theme::document_size(ui, 18.0))
                                        .weak(),
                                )
                                .truncate(),
                            )
                        },
                    );
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("property:{}:name", field.name),
                        label.inner.rect,
                    );
                    let mut edited = false;
                    if kind != field.kind {
                        field.change_kind(kind);
                        edited = true;
                    }
                    let retyped = edited;
                    // Letra a letra, um só passo do desfazer; o resto é um passo por ação.
                    let mut typed = false;
                    match field.kind {
                        Kind::Text | Kind::Number => {
                            // The same fixed, centred cell as the name, so both share one line.
                            let (input, clicked) = ui
                                .allocate_ui_with_layout(
                                    egui::vec2(value_width, 33.5),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        text_value(
                                            ui,
                                            &mut field.text,
                                            (&tab.document.path, field.name.as_str()),
                                            &mut field.editing,
                                            field.kind,
                                            value_width,
                                        )
                                    },
                                )
                                .inner;
                            if clicked.is_some() {
                                self.follow = clicked;
                            }
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("property:{}:value", field.name),
                                input.rect,
                            );
                            typed = input.changed();
                            edited |= typed;
                        }
                        Kind::Checkbox => {
                            let input = crate::theme::checkbox(ui, &mut field.checked);
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("property:{}:value", field.name),
                                input.rect,
                            );
                            edited |= input.changed();
                        }
                        Kind::List => {
                            let tags = field.name.eq_ignore_ascii_case("tags");
                            // A row that fits takes the same fixed, centred 33.5 px cell as the name and icon;
                            // the wrapped layout alone sits its chips below that centre line.
                            let fits = {
                                let font =
                                    FontId::proportional(crate::theme::document_size(ui, 18.0));
                                let chips: f32 = ui.fonts_mut(|fonts| {
                                    field
                                        .items
                                        .iter()
                                        .enumerate()
                                        .map(|(index, value)| {
                                            let link = (field.editing.item != Some(index))
                                                .then(|| link_target(value))
                                                .flatten();
                                            // O link mostra o apelido e leva o botão de editar.
                                            let (shown, button) = match &link {
                                                Some(target) => (link_label(target), 22.0),
                                                None => (value.as_str(), 0.0),
                                            };
                                            fonts
                                                .layout_no_wrap(
                                                    shown.to_owned(),
                                                    font.clone(),
                                                    egui::Color32::WHITE,
                                                )
                                                .size()
                                                .x
                                                .max(20.0)
                                                + 42.0
                                                + button
                                        })
                                        .sum()
                                });
                                // The add field shrinks to the room left (at least 48 px) rather than
                                // pushing a fitting row into the taller wrapped layout.
                                chips + 56.0 <= value_width
                            };
                            let mut row = |ui: &mut egui::Ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let mut remove = None;
                                for (index, value) in field.items.iter_mut().enumerate() {
                                    let fill = if tags {
                                        crate::theme::accent(ui).gamma_multiply(0.15)
                                    } else {
                                        egui::Color32::TRANSPARENT
                                    };
                                    let chip = egui::Frame::NONE
                                        .fill(fill)
                                        .corner_radius(8)
                                        .inner_margin(if tags {
                                            egui::Margin::symmetric(6, 2)
                                        } else {
                                            egui::Margin::ZERO
                                        })
                                        .show(ui, |ui| {
                                            ui.with_layout(
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    let (text, clicked) = list_item(
                                                        ui,
                                                        value,
                                                        (
                                                            &tab.document.path,
                                                            field.name.as_str(),
                                                            index,
                                                        ),
                                                        &mut field.editing,
                                                        tags,
                                                        value_width,
                                                    );
                                                    if clicked.is_some() {
                                                        self.follow = clicked;
                                                    }
                                                    typed |= text.changed();
                                                    edited |= text.changed();
                                                    ui.spacing_mut().button_padding =
                                                        egui::vec2(2.0, 0.0);
                                                    let cross = ui.add(
                                                        egui::Button::new(
                                                            RichText::new("×").size(14.0).weak(),
                                                        )
                                                        .frame_when_inactive(false),
                                                    );
                                                    crate::ui_probe::record(
                                                        ui.ctx(),
                                                        format!(
                                                            "property:{}:item:{index}:text",
                                                            field.name
                                                        ),
                                                        text.rect,
                                                    );
                                                    crate::ui_probe::record(
                                                        ui.ctx(),
                                                        format!(
                                                            "property:{}:item:{index}:remove",
                                                            field.name
                                                        ),
                                                        cross.rect,
                                                    );
                                                    if cross.clicked() {
                                                        remove = Some(index);
                                                    }
                                                },
                                            );
                                        });
                                    crate::ui_probe::record(
                                        ui.ctx(),
                                        format!("property:{}:item:{index}", field.name),
                                        chip.response.rect,
                                    );
                                }
                                if let Some(index) = remove {
                                    field.items.remove(index);
                                    field.editing = Editing::default();
                                    edited = true;
                                }
                                let entry = ui.add(
                                    TextEdit::singleline(&mut field.new_item)
                                        .id_salt((&tab.document.path, &field.name, "new-item"))
                                        .font(FontId::proportional(crate::theme::document_size(
                                            ui, 18.0,
                                        )))
                                        .frame(egui::Frame::NONE)
                                        .margin(egui::Margin::symmetric(4, 0))
                                        .desired_width(
                                            (ui.available_width() - 4.0).clamp(48.0, 140.0),
                                        )
                                        .hint_text(if field.items.is_empty() {
                                            "Vazio"
                                        } else {
                                            ""
                                        }),
                                );
                                crate::ui_probe::record(
                                    ui.ctx(),
                                    format!("property:{}:add", field.name),
                                    entry.rect,
                                );
                                field.editing.empty_entry =
                                    field.new_item.is_empty() && entry.has_focus();
                                if entry.lost_focus()
                                    && ui.input(|input| input.key_pressed(egui::Key::Enter))
                                    && !field.new_item.trim().is_empty()
                                {
                                    field.items.push(
                                        std::mem::take(&mut field.new_item).trim().to_owned(),
                                    );
                                    edited = true;
                                    entry.request_focus();
                                }
                            };
                            if fits {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(value_width, 33.5),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| row(ui),
                                );
                            } else {
                                ui.horizontal_wrapped(|ui| row(ui));
                            }
                        }
                        Kind::Other => {
                            ui.label(
                                RichText::new("Edite este valor no modo código-fonte")
                                    .size(13.0)
                                    .weak(),
                            );
                        }
                    }
                    if edited {
                        if !retyped {
                            field.original = None;
                        }
                        match field.value() {
                            Ok(value) => {
                                changed = Some((field.name.clone(), value, typed && !retyped));
                                self.error = None;
                            }
                            Err(error) => self.error = Some(error),
                        }
                    }
                    ui.end_row();
                }
            });
        let removed_name = removed.clone();
        let typing = changed
            .as_ref()
            .and_then(|(name, _, typed)| typed.then(|| name.clone()));
        let before = (removed.is_some() || changed.is_some()).then(|| tab.document.text.clone());
        let result = if let Some(name) = removed {
            Some(metadata::remove_property(&mut tab.document.text, &name))
        } else {
            changed.map(|(name, value, _)| {
                metadata::set_property(&mut tab.document.text, &name, value)
            })
        };
        if let Some(result) = result {
            match result {
                Ok(()) => {
                    tab.edited();
                    if let (Some(root), Some(before)) = (root, before) {
                        crate::editor_ui::record_property_edit(
                            ui.ctx(),
                            root,
                            &tab.document,
                            before,
                            typing.is_some(),
                            typing.is_some() && typing == self.typing,
                        );
                    }
                    self.typing = typing;
                    if let Some(name) = removed_name {
                        self.fields.retain(|field| field.name != name);
                    }
                    if let Ok(Some(parsed)) = metadata::frontmatter(&tab.document.text) {
                        self.header = tab.document.text[parsed.range].into();
                    }
                }
                Err(error) => {
                    self.error = Some(error);
                    // Nada foi gravado: o painel volta a mostrar o que está no arquivo.
                    self.fields = fields_of(&parsed.values);
                }
            }
        }
        if let Some(error) = &self.error {
            ui.colored_label(
                egui::Color32::from_rgb(220, 135, 110),
                RichText::new(error).size(12.0),
            );
        }
        let add = ui
            .scope(|ui| {
                ui.spacing_mut().button_padding = egui::vec2(6.0, 2.0);
                let fill = crate::theme::hover_fill(ui);
                ui.add(
                    egui::Button::new("+ Adicionar propriedade")
                        .fill(fill)
                        .corner_radius(6)
                        .min_size(egui::vec2(0.0, 31.5)),
                )
            })
            .inner
            .clicked();
        ui.add_space(29.0);
        add
    }
}
