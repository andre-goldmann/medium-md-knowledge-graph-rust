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
    let mut sync = use_signal(SyncState::load);
    let mut opened = use_signal(|| false);

    use_effect(move || {
        if opened() {
            return;
        }
        opened.set(true);
        let current = sync.read().clone();
        if current.origin.trim().is_empty() || current.token.trim().is_empty() {
            return;
        }
        match client::pull_all(&current) {
            Ok(summary) => {
                let mut next = sync.write();
                next.last_pull = Some(summary.finished_at);
                next.offline = summary.offline;
                next.last_error.clear();
                next.waiting = false;
                next.persist();
            }
            Err(err) => {
                let mut next = sync.write();
                next.last_error = err;
                next.waiting = false;
                next.persist();
            }
        }
    });

    rsx! {
        header { class: "top",
            button { onclick: move |_| screen.set(AppScreen::Articles), "Articles" }
            button { onclick: move |_| screen.set(AppScreen::Ideas), "Ideas" }
            button { onclick: move |_| screen.set(AppScreen::ProductOwner), "Product owner" }
            button { onclick: move |_| screen.set(AppScreen::Analyzed), "Analyzed ideas" }
            button { onclick: move |_| screen.set(AppScreen::Sync), "Sync" }
        }
        if sync.read().offline.graph_rebuilding {
            p { "The graph is rebuilding. Related-article reports stay on the last current graph." }
        }
        if !sync.read().last_error.is_empty() {
            p { "{sync.read().last_error}" }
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
    let mut token = use_signal(|| sync.read().token.clone());
    let mut message = use_signal(String::new);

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
                next.waiting = true;
                next.persist();
                drop(next);
                let current = sync.read().clone();
                match client::pull_all(&current) {
                    Ok(summary) => {
                        let mut next = sync.write();
                        next.last_pull = Some(summary.finished_at);
                        next.offline = summary.offline;
                        next.last_error.clear();
                        next.waiting = false;
                        next.persist();
                        message.set("Pull finished.".into());
                    }
                    Err(err) => {
                        let mut next = sync.write();
                        next.last_error = err.clone();
                        next.waiting = false;
                        next.persist();
                        message.set(err);
                    }
                }
            },
            "Pull now"
        }
        if let Some(ref at) = sync.read().last_pull {
            p { "Last pull: {at}" }
        }
        if sync.read().waiting {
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
    let mut detail = use_signal(|| None::<(String, String)>);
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
                        onclick: {
                            let path = article.path.clone();
                            let body = article.body.clone();
                            move |_| detail.set(Some((path.clone(), body.clone())))
                        },
                        "{article.title}"
                    }
                }
            }
        }
        if let Some((path, body)) = detail() {
            pre { "{body}" }
            if let Some(report) = offline.related_reports.get(&path) {
                h2 { "Related-article report" }
                pre { "{report}" }
            }
        }
    }
}

#[component]
fn IdeasScreen(sync: Signal<SyncState>) -> Element {
    let report = sync.read().offline.idea_report.clone();
    let mut agent = use_signal(|| "zai".to_string());
    let mut concept = use_signal(String::new);
    let mut after = use_signal(String::new);
    let mut message = use_signal(String::new);
    rsx! {
        h1 { "Ideas" }
        pre { "{report}" }
        h2 { "Start an Ideas run" }
        input { value: "{agent}", oninput: move |e| agent.set(e.value()), placeholder: "Agent: zai or grok" }
        input { value: "{concept}", oninput: move |e| concept.set(e.value()), placeholder: "Concept" }
        input { value: "{after}", oninput: move |e| after.set(e.value()), placeholder: "after day.month.year" }
        button {
            onclick: move |_| {
                let current = sync.read().clone();
                {
                    let mut next = sync.write();
                    next.waiting = true;
                    next.persist();
                }
                match client::start_ideas_run(&current, &agent(), &concept(), &after()) {
                    Ok(()) => {
                        let snapshot = sync.read().clone();
                        if let Ok(summary) = client::pull_all(&snapshot) {
                            let mut next = sync.write();
                            next.offline = summary.offline;
                            next.last_pull = Some(summary.finished_at);
                            next.waiting = false;
                            next.persist();
                        }
                        message.set("Ideas run finished.".into());
                    }
                    Err(err) => {
                        let mut next = sync.write();
                        next.waiting = false;
                        next.persist();
                        message.set(err);
                    }
                }
            },
            "Start Ideas run"
        }
        if !message().is_empty() {
            p { "{message}" }
        }
    }
}

#[component]
fn ProductOwnerScreen(sync: Signal<SyncState>) -> Element {
    let mut agent = use_signal(|| "zai".to_string());
    let mut idea = use_signal(String::new);
    let mut owner = use_signal(|| "andre-goldmann".to_string());
    let mut message = use_signal(String::new);
    let analyzed = sync.read().offline.analyzed.clone();
    rsx! {
        h1 { "Product owner" }
        input { value: "{agent}", oninput: move |e| agent.set(e.value()), placeholder: "Agent" }
        input { value: "{idea}", oninput: move |e| idea.set(e.value()), placeholder: "Published Idea name" }
        input { value: "{owner}", oninput: move |e| owner.set(e.value()), placeholder: "GitHub owner" }
        button {
            onclick: move |_| {
                let current = sync.read().clone();
                {
                    let mut next = sync.write();
                    next.waiting = true;
                    next.persist();
                }
                match client::start_product_owner(&current, &agent(), &idea(), &owner()) {
                    Ok(()) => {
                        let snapshot = sync.read().clone();
                        if let Ok(summary) = client::pull_all(&snapshot) {
                            let mut next = sync.write();
                            next.offline = summary.offline;
                            next.last_pull = Some(summary.finished_at);
                            next.waiting = false;
                            next.persist();
                        }
                        message.set("Product owner pass finished.".into());
                    }
                    Err(err) => {
                        let mut next = sync.write();
                        next.waiting = false;
                        next.persist();
                        message.set(err);
                    }
                }
            },
            "Start pass"
        }
        if !message().is_empty() {
            p { "{message}" }
        }
        for item in analyzed {
            article {
                h2 { "{item.name}" }
                pre { "{item.project_description}" }
                pre { "{item.backlog}" }
            }
        }
    }
}

#[component]
fn AnalyzedScreen(sync: Signal<SyncState>) -> Element {
    let analyzed = sync.read().offline.analyzed.clone();
    let mut draft = use_signal(String::new);
    let mut selected = use_signal(String::new);
    let mut message = use_signal(String::new);
    rsx! {
        h1 { "Analyzed ideas" }
        for item in analyzed {
            article {
                h2 { "{item.name}" }
                p { "{item.standing}" }
                pre { "{item.project_description}" }
                pre { "{item.backlog}" }
                button {
                    onclick: {
                        let name = item.name.clone();
                        let standing = item.standing.clone();
                        move |_| {
                            selected.set(name.clone());
                            draft.set(standing.clone());
                        }
                    },
                    "Edit standing"
                }
            }
        }
        if !selected().is_empty() {
            textarea {
                value: "{draft}",
                oninput: move |e| draft.set(e.value()),
            }
            button {
                onclick: move |_| {
                    let current = sync.read().clone();
                    match client::edit_standing(&current, &selected(), &draft()) {
                        Ok(()) => {
                            let mut next = sync.write();
                            if let Some(item) = next
                                .offline
                                .analyzed
                                .iter_mut()
                                .find(|idea| idea.name == selected())
                            {
                                item.standing = draft();
                            }
                            next.persist();
                            message.set("Standing saved.".into());
                        }
                        Err(err) => message.set(err),
                    }
                },
                "Save standing"
            }
        }
        if !message().is_empty() {
            p { "{message}" }
        }
    }
}
