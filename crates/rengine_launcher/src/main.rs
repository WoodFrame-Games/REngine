//! REngine Launcher — project list, new project, editor and .exe build.
//! Run with `cargo run -p rengine_launcher`.

use eframe::egui;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct LauncherApp {
    root: PathBuf,
    projects: Vec<String>,
    selected: Option<String>,
    new_name: String,
    status: String,
}

impl LauncherApp {
    fn new() -> Self {
        let root = env::var_os("RENGINE_PROJECTS")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Work\REngineProjects"));
        let mut app = Self {
            root,
            projects: Vec::new(),
            selected: None,
            new_name: String::new(),
            status: String::new(),
        };
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        self.projects.clear();
        if let Ok(entries) = fs::read_dir(&self.root) {
            for entry in entries.flatten() {
                if entry.path().join("project.ron").exists() {
                    self.projects
                        .push(entry.file_name().to_string_lossy().to_string());
                }
            }
        }
        self.projects.sort();
        if self.selected.is_none() {
            self.selected = self.projects.first().cloned();
        }
    }

    fn sibling_exe(name: &str) -> Option<PathBuf> {
        env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf))
            .map(|parent| parent.join(name))
    }

    fn run_cli(&mut self, args: &[&str]) {
        let Some(exe) = Self::sibling_exe("rengine.exe") else {
            self.status = "rengine.exe not found — build the workspace first".to_string();
            return;
        };
        match Command::new(exe).args(args).output() {
            Ok(output) => {
                let mut text = String::from_utf8_lossy(&output.stdout).to_string();
                text.push_str(&String::from_utf8_lossy(&output.stderr));
                self.status = text.trim().to_string();
            }
            Err(error) => self.status = format!("cannot run CLI: {error}"),
        }
    }

    fn run_project(&mut self, name: &str) {
        self.run_cli(&["build", name]);
        let dir = self.root.join(name).join("build");
        let exe = dir.join(format!("{name}.exe"));
        match Command::new(&exe).current_dir(&dir).spawn() {
            Ok(_) => self.status = format!("running {}", exe.display()),
            Err(error) => self.status = format!("cannot launch game: {error}"),
        }
    }

    fn spawn_tool(&mut self, exe_name: &str, arg: &str) {
        let Some(exe) = Self::sibling_exe(exe_name) else {
            self.status = format!("{exe_name} not found — build the workspace first");
            return;
        };
        match Command::new(exe).arg(arg).spawn() {
            Ok(_) => self.status = format!("started {exe_name} for {arg}"),
            Err(error) => self.status = format!("cannot start {exe_name}: {error}"),
        }
    }
}

impl eframe::App for LauncherApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("REngine Launcher");
            ui.label(format!("Projects: {}", self.root.display()));
            ui.separator();

            ui.horizontal(|ui| {
                ui.label("New project:");
                ui.text_edit_singleline(&mut self.new_name);
                if ui.button("Create").clicked() && !self.new_name.trim().is_empty() {
                    let name = self.new_name.trim().to_string();
                    self.run_cli(&["new", &name]);
                    self.refresh();
                    self.selected = Some(name);
                    self.new_name.clear();
                }
            });
            ui.separator();

            ui.heading("Projects");
            ui.horizontal(|ui| {
                if ui.button("Refresh").clicked() {
                    self.refresh();
                }
                if ui.button("Open folder").clicked() {
                    let _ = Command::new("explorer").arg(&self.root).spawn();
                }
            });

            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for project in &self.projects {
                        let selected = self.selected.as_deref() == Some(project.as_str());
                        if ui.selectable_label(selected, project).clicked() {
                            self.selected = Some(project.clone());
                        }
                    }
                });

            ui.separator();
            ui.horizontal(|ui| {
                let has_selection = self.selected.is_some();
                if ui
                    .add_enabled(has_selection, egui::Button::new("Open in Editor"))
                    .clicked()
                {
                    if let Some(name) = self.selected.clone() {
                        self.spawn_tool("rengine_editor.exe", &name);
                    }
                }
                if ui
                    .add_enabled(has_selection, egui::Button::new("Build EXE"))
                    .clicked()
                {
                    if let Some(name) = self.selected.clone() {
                        self.run_cli(&["build", &name]);
                    }
                }
                if ui
                    .add_enabled(has_selection, egui::Button::new("Run"))
                    .clicked()
                {
                    if let Some(name) = self.selected.clone() {
                        self.run_project(&name);
                    }
                }
            });

            ui.separator();
            ui.label("Status:");
            ui.text_edit_multiline(&mut self.status);
        });
    }
}

fn main() -> eframe::Result {
    eframe::run_native(
        "REngine Launcher",
        eframe::NativeOptions::default(),
        Box::new(|_cc| Ok(Box::new(LauncherApp::new()))),
    )
}
