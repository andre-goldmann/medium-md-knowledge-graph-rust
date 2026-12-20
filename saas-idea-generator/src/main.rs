//! saas-idea-generator: personal phone UI for the Article library and Ideas.

mod client;
mod state;

use dioxus::prelude::*;
use state::{AppScreen, SyncState};

fn main() {
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    let mut screen = use_signal(|| AppScreen::Sync);
    let sync = use_signal(SyncState::load);

    rsx! {
        header { class: "top",
            button { onclick: move |_| screen.set(AppScreen::Articles), "Articles" }
            button { onclick: move |_| screen.set(AppScreen::Ideas), "Ideas" }
            button { onclick: move |_| screen.set(AppScreen::ProductOwner), "Product owner" }
            button { onclick: move |_| screen.set(AppScreen::Analyzed), "Analyzed ideas" }
            button { onclick: move |_| screen.set(AppScreen::Sync), "Sync" }
        }
        main {
            match screen() {
                AppScreen::Sync => rsx! { SyncScreen { sync } },
                AppScreen::Articles => rsx! { ArticlesScreen { sync } },
                AppScreen::Ideas => rsx! { IdeasScreen { sync } },
                AppScreen::ProductOwner => rsx! { ProductOwnerScreen { sync } },
                AppScreen::Analyzed => rsx! { AnalyzedScreen { sync } },
            }
        }
    }
}

#[component]
fn SyncScreen(sync: Signal<SyncState>) -> Element {
    let mut origin = use_signal(|| sync.read().origin.clone());
    let mut token = use_signal(String::new);
    let mut message = use_signal(String::new);
    let mut waiting = use_signal(|| false);

    rsx! {
        h1 { "Sync" }
        label { "HTTPS origin" }
        input {
            value: "{origin}",
            oninput: move |e| origin.set(e.value()),
        }
        label { "Phone token" }
        input {
            r#type: "password",
            value: "{token}",
            oninput: move |e| token.set(e.value()),
        }
        button {
            onclick: move |_| {
                let mut next = sync.write();
                next.origin = origin();
                next.token = token();
                next.persist();
                message.set(String::new());
                waiting.set(true);
                match client::pull_all(&next) {
                    Ok(summary) => {
                        next.last_pull = Some(summary.finished_at);
                        next.offline = summary.offline;
                        next.persist();
                        message.set("Pull finished.".into());
                    }
                    Err(err) => message.set(err),
                }
                waiting.set(false);
            },
            "Pull now"
        }
        if let Some(ref at) = sync.read().last_pull {
            p { "Last pull: {at}" }
        }
        if waiting() {
            p { "Waiting on the backend…" }
        }
        if !message().is_empty() {
            p { "{message}" }
        }
    }
}

#[component]
fn ArticlesScreen(sync: Signal<SyncState>) -> Element {
    let mut query = use_signal(String::new);
    let offline = sync.read().offline.clone();
    let mut detail = use_signal(|| None::<String>);
    rsx! {
        h1 { "Articles" }
        input {
            placeholder: "Search",
            value: "{query}",
            oninput: move |e| query.set(e.value()),
        }
        ul {
            for article in offline.articles_filtered(&query()) {
                li {
                    key: "{article.path}",
                    button {
                        onclick: move |_| detail.set(Some(article.body.clone())),
                        "{article.title}"
                    }
                }
            }
        }
        if let Some(body) = detail() {
            pre { "{body}" }
        }
    }
}

#[component]
fn IdeasScreen(sync: Signal<SyncState>) -> Element {
    let report = sync.read().offline.idea_report.clone();
    rsx! {
        h1 { "Ideas" }
        pre { "{report}" }
    }
}

#[component]
fn ProductOwnerScreen(sync: Signal<SyncState>) -> Element {
    rsx! {
        h1 { "Product owner" }
        p { "Pick a published Idea and start a pass when the backend answers." }
    }
}

#[component]
fn AnalyzedScreen(sync: Signal<SyncState>) -> Element {
    rsx! {
        h1 { "Analyzed ideas" }
        pre { "{sync.read().offline.analyzed_json}" }
    }
}