//! Desktop app entry point and immediate-mode UI (egui via eframe 0.38).
//!
//! egui redraws the whole UI each frame from `State`; there are no widget objects to keep
//! in sync. Actions are collected during drawing and applied afterwards, which keeps
//! borrowing simple (no mutation of `tasks` while iterating over them).

mod state;

use eframe::egui;
use state::{Filter, State};

struct App {
    state: State,
}

enum Action {
    Toggle(u64),
    Remove(u64),
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let s = &mut self.state;
        let mut actions = Vec::new();
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Tasks");
            ui.horizontal(|ui| {
                let input = ui.text_edit_singleline(&mut s.draft);
                let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Add").clicked() || enter {
                    s.submit();
                    input.request_focus();
                }
            });
            if let Some(msg) = s.error {
                ui.colored_label(ui.visuals().error_fg_color, msg);
            }
            ui.horizontal(|ui| {
                ui.selectable_value(&mut s.filter, Filter::All, "All");
                ui.selectable_value(&mut s.filter, Filter::Active, "Active");
                ui.selectable_value(&mut s.filter, Filter::Completed, "Completed");
            });
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                for task in s.visible() {
                    ui.horizontal(|ui| {
                        let mut done = task.done;
                        if ui.checkbox(&mut done, task.text.as_str()).clicked() {
                            actions.push(Action::Toggle(task.id));
                        }
                        if ui.small_button("✕").clicked() {
                            actions.push(Action::Remove(task.id));
                        }
                    });
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(format!("{} remaining", s.remaining()));
                if ui.button("Clear completed").clicked() {
                    s.clear_completed();
                }
            });
        });
        for a in actions {
            match a {
                Action::Toggle(id) => s.toggle(id),
                Action::Remove(id) => s.remove(id),
            }
        }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Tasks")
            .with_inner_size([420.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        "my-desktop",
        options,
        Box::new(|_cc| {
            Ok(Box::new(App {
                state: State::default(),
            }))
        }),
    )
}
