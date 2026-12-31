#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod apispec;
mod app;
#[cfg(test)]
mod b15_qa_tests;
#[cfg(test)]
mod b15c_fix_tests;
#[cfg(test)]
mod b15c_qa_tests;
#[cfg(test)]
mod b15d_qa_tests;
#[cfg(test)]
mod b15d_tests;
#[cfg(test)]
mod b23_qa_tests;
mod brucheck;
mod cachefs;
mod codeedit;
mod codegen;
mod collconfig;
mod collnew;
#[cfg(test)]
mod collnew_tests;
mod cookies;
mod curl;
mod default_headers;
mod devtools;
mod dotenv;
mod dotenvrows;
mod editor;
mod engine;
mod envio;
mod envmodel;
mod example_page;
#[cfg(test)]
mod fix1_tests;
mod folderconfig;
mod foldersearch;
#[cfg(test)]
mod foldersearch_tests;
mod fsops;
mod globalenv;
mod globalsearch;
mod graphql;
mod grpc;
mod links;
mod markdown;
mod mdtoolbar;
mod migrate;
mod mock;
mod mounts;
mod mycomputer;
mod network;
mod npminstall;
#[cfg(test)]
mod npminstall_tests;
mod oauth2;
mod openapi_sync;
mod palettes;
mod picker;
mod prefs;
mod prettify;
mod prompts;
mod query;
mod response;
mod runner;
mod secret_popover;
mod sensitive;
mod sensitive_scan;
mod sidebar;
mod sse;
#[cfg(all(test, unix))]
mod test_fs;
#[cfg(test)]
mod test_time;
mod theme;
mod toast;
mod transfer;
mod uploads;
mod varpanel;
mod vartype;
mod workspace;
mod workspaces;
mod ws;
mod wsops;

use eframe::egui;

fn main() -> eframe::Result {
    app::install_panic_hook();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(egui::IconData {
                rgba: theme::LOGO.to_vec(),
                width: 64,
                height: 64,
            })
            .with_inner_size([1240., 810.])
            .with_min_inner_size([940., 620.]),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Bruno Native",
        options,
        Box::new(|cc| {
            theme::install(&cc.egui_ctx);
            Ok(Box::new(app::App::new(&cc.egui_ctx)?))
        }),
    );
    // The last preferences saved go to disk before the process ends.
    workspace::Preferences::flush();
    result
}
