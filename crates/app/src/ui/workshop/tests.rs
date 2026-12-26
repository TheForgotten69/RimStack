use super::Workshop;
use crate::ui::divider::SidePane;
use crate::ui::layout_checks::check_scene;
use crate::ui::made_up::made_up;
use crate::ui::shell::Shell;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::watch::{self, Seen};
use crate::ui::{Options, install};
use crate::workspace::browse::{Offer, Related, Sort};
use gpui::{AppContext, Entity, HeadlessAppContext, Pixels, Point, Size, WindowHandle, size};
use std::sync::Arc;
use std::time::{Duration, Instant};

type Shape<'a> = &'a dyn Fn(&Theme) -> Size<Pixels>;

type Opened = (
    tempfile::TempDir,
    HeadlessAppContext,
    WindowHandle<Shell>,
    Entity<Workshop>,
);

const ACTIVE: &str = rimstack_core::sources::browse::HARMONY;
const BY_STEAMCMD: &str = "3100000001";
const INACTIVE: &str = "3100000004";

/// Beside those on the download list and those neither listed nor installed, an item of each
/// standing: active, inactive, and one Steam knows nothing of.
fn install_some(tmp: &std::path::Path, app: &crate::App) {
    let steam = tmp.join("fx/steam/workshop/content/294100");
    let folders = [
        (steam.join(ACTIVE), "fixture.active"),
        (steam.join(INACTIVE), "fixture.inactive"),
        (tmp.join("fx/game/Mods").join(BY_STEAMCMD), "fixture.copy"),
    ];
    for (folder, id) in folders {
        std::fs::create_dir_all(folder.join("About")).unwrap();
        let about = format!(
            "<ModMetaData><packageId>{id}</packageId><name>{id}</name><supportedVersions><li>1.6</li></supportedVersions></ModMetaData>"
        );
        std::fs::write(folder.join("About/About.xml"), about).unwrap();
    }
    let list = tmp.join("fx/config/Config/ModsConfig.xml");
    let written = std::fs::read_to_string(&list).unwrap();
    let last = "    <li>fixture.mod040</li>";
    let with = written.replace(last, &format!("    <li>fixture.active</li>\n{last}"));
    assert_ne!(with, written);
    std::fs::write(&list, with).unwrap();
    crate::jobs::waiting_here(|| app.rescan());
}

fn opened(text_scale: f32, window: Shape<'_>, browse: Option<&str>) -> Opened {
    let (tmp, app) = made_up();
    install_some(tmp.path(), &app);
    let app = app.browsing_fixture(true);
    let text = crate::ui::made_up::text_system();
    let mut cx = HeadlessAppContext::with_asset_source(text, Arc::new(crate::ui::assets::Assets));
    let options = Options {
        section: crate::ui::section::Section::Workshop,
        text_scale: Some(text_scale),
        browse: browse.map(str::to_string),
        ..Options::default()
    };
    cx.update(|cx| install(Arc::new(app), &options, cx));
    let shape = cx.update(|cx| window(cx.global::<Theme>()));
    let shell = cx
        .open_window(shape, |window, cx| {
            cx.new(|cx| Shell::new(&options, window, cx))
        })
        .unwrap();
    let workshop = cx
        .update(|cx| {
            shell.read(cx).map(|shell| {
                shell
                    .sections
                    .made::<crate::ui::workshop::Workshop>()
                    .unwrap()
            })
        })
        .unwrap();
    wait(&mut cx, &workshop, "the first results", |w| {
        !w.searching && !w.rows.is_empty()
    });
    if browse == Some("details") {
        wait(&mut cx, &workshop, "the details", |w| {
            w.opened.shown.is_some()
        });
    }
    cx.run_until_parked();
    (tmp, cx, shell, workshop)
}

fn wait(
    cx: &mut HeadlessAppContext,
    workshop: &Entity<Workshop>,
    what: &str,
    done: impl Fn(&Workshop) -> bool,
) {
    let started = Instant::now();
    while !cx.update(|cx| done(workshop.read(cx))) {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "waited for {what}"
        );
        crate::ui::made_up::step(cx);
    }
}

fn first_window(_: &Theme) -> Size<Pixels> {
    size(crate::ui::WINDOW.0, crate::ui::WINDOW.1)
}

#[test]
fn the_made_up_database_is_searched_filtered_and_an_item_opened_with_its_description() {
    let (_tmp, mut cx, _shell, workshop) = opened(1.0, &first_window, Some("details"));
    cx.update(|cx| {
        let w = workshop.read(cx);
        assert!(w.total > 0, "total {}", w.total);
        let shown = w.opened.shown.as_ref().unwrap();
        assert_eq!(shown.row.id, "3100000002");
        let parts = shown.description(&w.opened.images);
        assert!(parts.iter().any(|p| !p.blocks.is_empty()));
        assert!(!w.sorts.is_empty() && !w.sort_label.is_empty());
    });
    let all = cx.update(|cx| workshop.read(cx).total);
    let tag = cx.update(|cx| workshop.read(cx).sidebar.types[0].id.clone());
    cx.update(|cx| workshop.update(cx, |w, cx| w.toggle_tag(tag.clone(), false, cx)));
    wait(&mut cx, &workshop, "the filtered results", |w| {
        !w.searching && w.total < all
    });
    assert!(cx.update(|cx| !workshop.read(cx).sidebar.chips.is_empty()));
    cx.update(|cx| workshop.update(cx, |w, cx| w.clear_all(cx)));
    wait(&mut cx, &workshop, "every result again", |w| {
        !w.searching && w.total == all
    });
}

#[test]
fn a_further_page_that_fails_keeps_the_results_already_shown() {
    let (_tmp, mut cx, _shell, workshop) = opened(1.0, &first_window, None);
    let shown = cx.update(|cx| workshop.read(cx).rows.clone());
    assert!(!shown.is_empty());
    let refused = std::io::Error::from(std::io::ErrorKind::TimedOut);
    let failed = rimstack_core::base::error::Error::file(std::path::Path::new("page"), refused);
    cx.update(|cx| workshop.update(cx, |w, cx| w.arrived(Err(failed), true, 99, cx)));
    cx.update(|cx| {
        let w = workshop.read(cx);
        assert_eq!(w.rows, shown);
        assert!(w.problem.is_empty() && !w.more);
    });
}

#[test]
fn a_related_list_replaces_the_results_until_back() {
    let (_tmp, mut cx, _shell, workshop) = opened(1.0, &first_window, None);
    let all = cx.update(|cx| workshop.read(cx).rows.len());
    cx.update(|cx| {
        workshop.update(cx, |w, cx| {
            w.show_related("3100000002".into(), Related::Requires, cx)
        })
    });
    wait(&mut cx, &workshop, "the requirements", |w| !w.searching);
    cx.update(|cx| {
        let w = workshop.read(cx);
        let (_, id, title) = w.related.last().unwrap();
        assert_eq!(id, "3100000002");
        assert!(!title.is_empty(), "the subject's title is known");
    });
    cx.update(|cx| workshop.update(cx, |w, cx| w.leave(0, cx)));
    wait(&mut cx, &workshop, "the results again", |w| !w.searching);
    cx.update(|cx| {
        let w = workshop.read(cx);
        assert!(w.related.is_empty());
        assert_eq!(w.rows.len(), all);
    });
}

#[test]
fn filters_narrow_an_author_s_mods_and_stay_on_them() {
    let (_tmp, mut cx, _shell, workshop) = opened(1.0, &first_window, None);
    let ids = |cx: &mut HeadlessAppContext| -> Vec<String> {
        cx.update(|cx| {
            workshop
                .read(cx)
                .rows
                .iter()
                .map(|r| r.id.clone())
                .collect()
        })
    };
    let related = |w: &Workshop| w.related.last().map(|(which, _, _)| *which);
    cx.update(|cx| {
        workshop.update(cx, |w, cx| {
            w.show_related("3100000002".into(), Related::SameAuthor, cx)
        })
    });
    wait(&mut cx, &workshop, "the author's mods", |w| !w.searching);
    let all = ids(&mut cx);
    assert!(all.iter().any(|id| id == "3100000001") && all.len() > 1);

    cx.update(|cx| workshop.update(cx, |w, cx| w.toggle_tag("1.5".into(), true, cx)));
    wait(&mut cx, &workshop, "those for 1.5", |w| !w.searching);
    assert_eq!(ids(&mut cx), ["3100000001"]);
    cx.update(|cx| {
        let w = workshop.read(cx);
        assert_eq!(related(w), Some(Related::SameAuthor));
        assert_eq!(w.sidebar.chips.len(), 1);
        let version = w.sidebar.versions.iter().find(|f| f.id == "1.5").unwrap();
        assert!(version.include);
        assert_eq!(
            version.count,
            Some(rimstack_core::base::sentence::Sentence::Number(1))
        );
    });

    cx.update(|cx| workshop.update(cx, |w, cx| w.clear_filter("tag:1.5".into(), cx)));
    wait(&mut cx, &workshop, "all of them again", |w| !w.searching);
    assert_eq!(ids(&mut cx), all);
    cx.update(|cx| workshop.update(cx, |w, cx| w.clear_all(cx)));
    wait(&mut cx, &workshop, "the search", |w| !w.searching);
    assert_eq!(cx.update(|cx| related(workshop.read(cx))), None);
}

#[test]
fn an_author_is_a_filter_the_search_is_made_within_and_taken_up_again_without() {
    let (_tmp, mut cx, _shell, workshop) = opened(1.0, &first_window, None);
    let act = |cx: &mut HeadlessAppContext,
               act: &dyn Fn(&mut Workshop, &mut gpui::Context<Workshop>)| {
        cx.update(|cx| workshop.update(cx, |w, cx| act(w, cx)));
        wait(cx, &workshop, "the results", |w| !w.searching);
        cx.update(|cx| {
            let w = workshop.read(cx);
            let text = w.asked.as_ref().unwrap().text.clone();
            assert_eq!(w.field.read(cx).text(), text);
            let mut ids: Vec<String> = w.rows.iter().map(|r| r.id.clone()).collect();
            ids.sort();
            let name = w.related.last().cloned().map(|(_, _, name)| name);
            (name, text, ids)
        })
    };
    let extras = Some("Fixture Storage Extras".to_string());
    let by = |id: &'static str| {
        move |w: &mut Workshop, cx: &mut gpui::Context<Workshop>| {
            w.show_related(id.into(), Related::SameAuthor, cx)
        }
    };
    let searched = act(&mut cx, &|w, cx| w.search("extras".into(), cx));
    assert_eq!(searched.2, ["3100000002"]);

    let (author, text, all) = act(&mut cx, &by("3100000002"));
    assert_eq!((author, text.as_str()), (extras.clone(), ""));
    assert_eq!(all, ["3100000001", "3100000002", "3100000004"]);
    assert_eq!(act(&mut cx, &|w, cx| w.leave(0, cx)), searched);

    act(&mut cx, &by("3100000002"));
    let (author, _, ids) = act(&mut cx, &|w, cx| w.search("royal".into(), cx));
    assert_eq!((author, ids), (extras.clone(), vec!["3100000004".into()]));
    let (author, _, ids) = act(&mut cx, &|w, cx| w.search(String::new(), cx));
    assert_eq!((author, ids), (extras, all));
    act(&mut cx, &|w, cx| w.search("harmony".into(), cx));
    let (author, text, ids) = act(&mut cx, &|w, cx| w.leave(0, cx));
    assert_eq!((author, text.as_str()), (None, "harmony"));
    assert!(ids.iter().any(|id| id == ACTIVE));

    act(&mut cx, &by(ACTIVE));
    let (author, _, ids) = act(&mut cx, &|w, cx| w.search("w:3100000005".into(), cx));
    assert_eq!((author, ids), (None, vec!["3100000005".into()]));
    let (author, _, _) = act(&mut cx, &by("3100000005"));
    assert_eq!(author.as_deref(), Some("Fixture Deutsch"));
    let (author, _, _) = act(&mut cx, &|w, cx| w.show_collections(true, cx));
    assert_eq!(author, None);
}

#[test]
fn the_same_author_is_offered_without_a_name_only_with_a_key() {
    let (_tmp, mut cx, shell, workshop) = opened(1.0, &first_window, None);
    let mut offered = |id: &str, key_mode: bool, collection: bool| {
        cx.update(|cx| workshop.update(cx, |w, cx| w.select(id.to_string(), cx)));
        wait(&mut cx, &workshop, "the item", |w| {
            w.opened
                .shown
                .as_ref()
                .is_some_and(|s| s.row.id == id && s.loaded)
        });
        watch::start();
        cx.update(|cx| {
            workshop.update(cx, |w, cx| {
                w.key_mode = key_mode;
                let shown = w.opened.shown.as_mut().unwrap();
                std::rc::Rc::get_mut(shown).unwrap().collection = collection;
                cx.notify()
            })
        });
        cx.update_window(shell.into(), |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx)
        })
        .unwrap();
        let seen = watch::take();
        assert!(seen.iter().any(|s| s.text == "Needed by"));
        seen.iter().any(|s| s.text == "Same author")
    };
    let (named, unnamed) = ("3100000002", "3100000003");
    assert!(offered(named, false, false) && offered(named, true, false));
    assert!(!offered(unnamed, false, false) && offered(unnamed, true, false));
    assert!(!offered(unnamed, true, true), "a collection is not a mod");
}

#[test]
fn what_needs_a_mod_is_searched_filtered_and_left_for_the_list_it_was_opened_from() {
    let (_tmp, mut cx, _shell, workshop) = opened(1.0, &first_window, None);
    let act = |cx: &mut HeadlessAppContext,
               act: &dyn Fn(&mut Workshop, &mut gpui::Context<Workshop>)| {
        cx.update(|cx| workshop.update(cx, |w, cx| act(w, cx)));
        wait(cx, &workshop, "the results", |w| !w.searching);
        cx.update(|cx| {
            let w = workshop.read(cx);
            let mut ids: Vec<String> = w.rows.iter().map(|r| r.id.clone()).collect();
            ids.sort();
            (w.related.last().map(|(which, ..)| *which), ids)
        })
    };
    let needed = Some(Related::NeededBy);
    let (which, all) = act(&mut cx, &|w, cx| {
        w.show_related(ACTIVE.into(), Related::NeededBy, cx)
    });
    assert_eq!((which, all.len()), (needed, 4));
    let (which, ids) = act(&mut cx, &|w, cx| w.search("storage".into(), cx));
    assert_eq!(which, needed);
    assert_eq!(ids, ["3100000001", "3100000002"]);
    let (which, ids) = act(&mut cx, &|w, cx| w.toggle_tag("1.5".into(), true, cx));
    assert_eq!((which, ids), (needed, vec!["3100000001".into()]));
    let (which, _) = act(&mut cx, &|w, cx| {
        w.show_related("3100000002".into(), Related::Requires, cx)
    });
    assert_eq!(which, Some(Related::Requires));
    assert_eq!(act(&mut cx, &|w, cx| w.clear_all(cx)).0, None);

    cx.update(|cx| {
        workshop.update(cx, |w, cx| {
            (w.key_mode, w.collections) = (true, true);
            w.show_related(ACTIVE.into(), Related::NeededBy, cx);
            assert!(!w.collections);
            w.search("storage".into(), cx);
            w.leave(0, cx);
            assert!(w.collections && w.related.is_empty());
            assert_eq!(w.asked.as_ref().unwrap().text, "storage");
        })
    });
}

#[test]
fn related_lists_narrow_one_another_and_each_is_left_alone() {
    let (_tmp, mut cx, _shell, workshop) = opened(1.0, &first_window, None);
    let act = |cx: &mut HeadlessAppContext,
               act: &dyn Fn(&mut Workshop, &mut gpui::Context<Workshop>)| {
        cx.update(|cx| workshop.update(cx, |w, cx| act(w, cx)));
        wait(cx, &workshop, "the results", |w| !w.searching);
        cx.update(|cx| {
            let w = workshop.read(cx);
            let mut ids: Vec<String> = w.rows.iter().map(|r| r.id.clone()).collect();
            ids.sort();
            let shown: Vec<Related> = w.related.iter().map(|(which, ..)| *which).collect();
            (shown, w.asked.as_ref().unwrap().text.clone(), ids)
        })
    };
    let show = |id: &'static str, which: Related| {
        move |w: &mut Workshop, cx: &mut gpui::Context<Workshop>| {
            w.show_related(id.into(), which, cx)
        }
    };
    use Related::{NeededBy, Requires, SameAuthor};
    let (one, two, four) = ("3100000001", "3100000002", "3100000004");
    let searched = act(&mut cx, &|w, cx| w.search("fixture".into(), cx));

    act(&mut cx, &show(ACTIVE, NeededBy));
    let (shown, _, ids) = act(&mut cx, &show(two, SameAuthor));
    assert_eq!(shown, [NeededBy, SameAuthor]);
    assert_eq!(ids, [one, two, four]);
    let (_, _, ids) = act(&mut cx, &|w, cx| w.search("storage".into(), cx));
    assert_eq!(ids, [one, two]);
    let (shown, text, ids) = act(&mut cx, &show(one, NeededBy));
    assert_eq!(shown, [NeededBy, SameAuthor, NeededBy]);
    assert_eq!((text.as_str(), ids), ("storage", vec![two.to_string()]));
    assert_eq!(act(&mut cx, &show(one, NeededBy)).0.len(), 3);

    let (shown, _, ids) = act(&mut cx, &show(ACTIVE, SameAuthor));
    assert_eq!(shown, [NeededBy, NeededBy, SameAuthor]);
    assert!(ids.is_empty(), "no mod of its author needs both");
    let (shown, text, ids) = act(&mut cx, &|w, cx| w.leave(2, cx));
    assert_eq!(
        (shown, text.as_str()),
        (vec![NeededBy, NeededBy], "storage")
    );
    assert_eq!(ids, [two]);

    let (shown, text, _) = act(&mut cx, &show(two, Requires));
    assert_eq!((shown, text.as_str()), (vec![Requires], ""));
    act(&mut cx, &|w, cx| w.clear_all(cx));

    act(&mut cx, &|w, cx| w.search("fixture".into(), cx));
    act(&mut cx, &show(ACTIVE, NeededBy));
    act(&mut cx, &show(two, SameAuthor));
    assert_eq!(act(&mut cx, &|w, cx| w.leave(0, cx)).0, [SameAuthor]);
    assert_eq!(act(&mut cx, &|w, cx| w.leave(0, cx)), searched);
}

#[test]
fn a_related_list_is_sorted_and_the_sort_of_the_search_comes_back() {
    let (_tmp, mut cx, _shell, workshop) = opened(1.0, &first_window, None);
    let act = |cx: &mut HeadlessAppContext,
               act: &dyn Fn(&mut Workshop, &mut gpui::Context<Workshop>)| {
        cx.update(|cx| workshop.update(cx, |w, cx| act(w, cx)));
        wait(cx, &workshop, "the results", |w| !w.searching);
        cx.update(|cx| {
            let w = workshop.read(cx);
            let ids: Vec<String> = w.rows.iter().map(|r| r.id.clone()).collect();
            let chosen = w.sorts.iter().find(|sort| sort.chosen).unwrap().id;
            let offered: Vec<&str> = w.sorts.iter().map(|sort| sort.id).collect();
            (chosen, offered, ids)
        })
    };
    let (one, two, four) = ("3100000001", "3100000002", "3100000004");
    cx.update(|cx| {
        workshop.update(cx, |w, _| {
            w.offered = vec![
                Sort::Relevance,
                Sort::Trending { days: 7 },
                Sort::MostRecent,
            ];
            w.wanted_sort = "trending7".into();
            w.settle_sort();
            assert!(
                w.sorts
                    .iter()
                    .any(|sort| sort.chosen && sort.id == "trending7")
            );
        })
    });
    let (chosen, offered, ids) = act(&mut cx, &|w, cx| {
        w.show_related(two.into(), Related::SameAuthor, cx)
    });
    assert_eq!(chosen, "recent");
    assert_eq!(offered, ["subscribed", "recent", "updated"]);
    assert_eq!(ids, [four, two, one]);
    assert_eq!(
        cx.update(|cx| workshop.read(cx).wanted_sort.clone()),
        "trending7"
    );

    let (_, _, ids) = act(&mut cx, &|w, cx| w.choose_sort("subscribed", cx));
    assert_eq!(ids, [one, four, two]);
    let (_, _, ids) = act(&mut cx, &|w, cx| w.choose_sort("updated", cx));
    assert_eq!(ids, [four, one, two]);
    let (_, offered, _) = act(&mut cx, &|w, cx| w.search("storage".into(), cx));
    assert_eq!(offered[0], "relevance");
    assert_eq!(cx.update(|cx| workshop.read(cx).related.len()), 1);
}

/// Where `text` is drawn once `act` is done, by nothing but what `act` changed.
fn drawn_after(
    cx: &mut HeadlessAppContext,
    shell: WindowHandle<Shell>,
    text: &str,
    act: impl FnOnce(&mut HeadlessAppContext),
) -> Point<Pixels> {
    watch::start();
    act(cx);
    cx.run_until_parked();
    cx.update_window(shell.into(), |_, window, cx| window.draw(cx).clear(cx))
        .unwrap();
    let seen = watch::take();
    let last = seen.iter().rfind(|s| s.text == text);
    last.unwrap_or_else(|| panic!("{text} is not drawn"))
        .bounds
        .center()
}

fn press(cx: &mut HeadlessAppContext, shell: WindowHandle<Shell>, at: Point<Pixels>) {
    use gpui::{MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};
    cx.update_window(shell.into(), |_, window, cx| {
        let down = MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            click_count: 1,
            ..Default::default()
        };
        window.dispatch_event(PlatformInput::MouseDown(down), cx);
        let up = MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            click_count: 1,
            ..Default::default()
        };
        window.dispatch_event(PlatformInput::MouseUp(up), cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn drawn_with(browse: Option<&'static str>) -> impl Fn(f32, Shape<'_>) -> Vec<Seen> {
    drawn_on(browse, None)
}

fn drawn_on(
    browse: Option<&'static str>,
    item: Option<&'static str>,
) -> impl Fn(f32, Shape<'_>) -> Vec<Seen> {
    drawn_so(browse, item, None)
}

fn drawn_so(
    browse: Option<&'static str>,
    item: Option<&'static str>,
    side: Option<Pixels>,
) -> impl Fn(f32, Shape<'_>) -> Vec<Seen> {
    move |text_scale, window| {
        let (_tmp, mut cx, shell, workshop) = opened(text_scale, window, browse);
        if let Some(item) = item {
            cx.update(|cx| workshop.update(cx, |w, cx| w.select(item.to_string(), cx)));
            wait(&mut cx, &workshop, "the item", |w| {
                w.opened.shown.as_ref().is_some_and(|s| s.row.id == item)
            });
        }
        if let Some(side) = side {
            cx.update(|cx| workshop.update(cx, |w, cx| w.side.set(side, cx)));
        }
        watch::start();
        cx.update(|cx| workshop.update(cx, |_, cx| cx.notify()));
        cx.update_window(shell.into(), |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx)
        })
        .unwrap();
        watch::take()
    }
}

#[test]
fn a_card_activates_its_mod_and_follows_the_load_order() {
    let (_tmp, mut cx, shell, workshop) = opened(1.0, &first_window, None);
    let mods = cx
        .update(|cx| shell.read(cx).map(|shell| shell.sections.mods.clone()))
        .unwrap();
    let started = Instant::now();
    while cx.update(|cx| crate::ui::order::read(cx).active.is_empty()) {
        assert!(started.elapsed() < Duration::from_secs(20), "no load order");
        crate::ui::made_up::step(&cx);
    }
    let offer = |cx: &mut HeadlessAppContext, id: &str| {
        cx.update(|cx| {
            let active = crate::ui::order::read(cx).active;
            let rows = &workshop.read(cx).rows;
            rows.iter().find(|r| r.id == id).unwrap().offer(&active)
        })
    };
    assert!(matches!(offer(&mut cx, ACTIVE), Some(Offer::Deactivate(_))));
    assert!(matches!(offer(&mut cx, INACTIVE), Some(Offer::Activate(_))));

    let activate = drawn_after(&mut cx, shell, "Activate", |cx| {
        cx.update(|cx| workshop.update(cx, |w, cx| w.search(format!("w:{INACTIVE}"), cx)));
        wait(cx, &workshop, "the one item", |w| {
            !w.searching && w.rows.len() == 1
        });
    });
    let deactivate = drawn_after(&mut cx, shell, "Deactivate", |cx| {
        press(cx, shell, activate)
    });
    assert!(matches!(
        offer(&mut cx, INACTIVE),
        Some(Offer::Deactivate(_))
    ));
    drawn_after(&mut cx, shell, "Activate", |cx| {
        press(cx, shell, deactivate)
    });
    assert!(matches!(offer(&mut cx, INACTIVE), Some(Offer::Activate(_))));
    drawn_after(&mut cx, shell, "Deactivate", |cx| {
        cx.update(|cx| mods.update(cx, |mods, cx| mods.undo(cx)))
    });
    assert!(
        cx.update(|cx| workshop.read(cx).selected.is_empty()),
        "a press on the button does not open the item"
    );
}

#[test]
fn removing_an_item_is_asked_first_as_where_it_came_from_allows() {
    use crate::ui::navigate::{Go, go};
    let (_tmp, mut cx, _shell, workshop) = opened(1.0, &first_window, None);
    let removal = |cx: &mut HeadlessAppContext, id: &str| {
        cx.update(|cx| {
            let rows = &workshop.read(cx).rows;
            rows.iter()
                .find(|r| r.id == id)
                .unwrap()
                .removal(&[])
                .unwrap()
        })
    };
    let (subscribed, copy) = (removal(&mut cx, INACTIVE), removal(&mut cx, BY_STEAMCMD));
    assert!(subscribed.subscribed && !copy.subscribed);
    for (ask, title) in [
        (
            Go::AskUnsubscribe(subscribed.mod_id),
            "Unsubscribe from fixture.inactive",
        ),
        (Go::AskBin(copy.mod_id), "Move fixture.copy to the bin?"),
    ] {
        cx.update(|cx| go(ask, cx));
        cx.run_until_parked();
        let shown = cx.update(|cx| crate::ui::prompt::shown(cx));
        let (said, _, danger) = shown.expect(title);
        assert!(said == title && danger, "{said}");
    }
}

#[test]
fn several_cards_sit_side_by_side_at_every_text_size() {
    for text_scale in [0.85, 1.0, 1.15, 1.6] {
        let seen = drawn_with(None)(text_scale, &first_window);
        let adds: Vec<_> = seen.iter().filter(|s| s.text == "Add").collect();
        let top = adds.first().unwrap().bounds.top();
        let beside = adds.iter().filter(|s| s.bounds.top() == top).count();
        assert!(beside >= 2, "{beside} across at {text_scale}");
    }
}

#[test]
fn the_side_pane_is_dragged_by_its_edge_stops_at_its_bounds_and_keeps_its_width() {
    let (_tmp, mut cx, shell, workshop) = opened(1.0, &first_window, None);
    let theme = cx.update(|cx| cx.global::<Theme>().clone());
    let shown = |cx: &mut HeadlessAppContext| {
        cx.update_window(shell.into(), |_, window, cx| {
            window.draw(cx).clear(cx);
            workshop.read(cx).layout(&theme, window).column_width
        })
        .unwrap()
    };
    let mut edge = {
        let width = shown(&mut cx);
        assert_eq!(width, SidePane::first(&theme));
        let right = crate::ui::WINDOW.0 - theme::GAP_WIDE;
        gpui::point(
            right - width - theme::GAP_LARGE / 2.,
            crate::ui::WINDOW.1 / 2.,
        )
    };
    let mut drag = |cx: &mut HeadlessAppContext, by: Pixels| {
        let to = gpui::point(edge.x + by, edge.y);
        cx.update_window(shell.into(), |_, window, cx| {
            let left = gpui::MouseButton::Left;
            let moved = |position| gpui::MouseMoveEvent {
                position,
                pressed_button: Some(left),
                modifiers: Default::default(),
            };
            window.dispatch_event(
                gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                    button: left,
                    position: edge,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            for position in [gpui::point(edge.x + by / 2., edge.y), to, to] {
                window.dispatch_event(gpui::PlatformInput::MouseMove(moved(position)), cx);
                window.draw(cx).clear(cx);
            }
            window.dispatch_event(
                gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                    button: left,
                    position: to,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
        edge = to;
        shown(cx)
    };
    let narrower = SidePane::first(&theme) - theme.sized(40.);
    assert_eq!(drag(&mut cx, theme.sized(40.)), narrower);
    cx.advance_clock(crate::ui::divider::SETTLED * 2);
    cx.run_until_parked();
    let kept = cx.update(|cx| crate::ui::app(cx).side_pane("Workshop"));
    assert_eq!(kept, Some(f32::from(narrower).round()));
    assert_eq!(
        drag(&mut cx, theme.sized(200.)),
        SidePane::least(&theme),
        "no narrower than its least"
    );
}

#[test]
fn the_workshop_fits_with_its_side_pane_at_its_least_and_its_most() {
    for (browse, side) in [
        ("list", Pixels::ZERO),
        ("details", Pixels::ZERO),
        ("details", Pixels::MAX),
    ] {
        check_scene(
            &format!("Workshop, {browse}, side pane dragged to {side}"),
            10,
            &first_window,
            drawn_so(Some(browse), None, Some(side)),
        );
    }
}

#[test]
fn the_workshop_fits_at_every_text_size() {
    let smallest = |theme: &Theme| size(theme.sized(1000.), theme.sized(560.));
    check_scene(
        "Workshop, with the list",
        10,
        &first_window,
        drawn_with(Some("list")),
    );
    check_scene(
        "Workshop, with the details",
        10,
        &first_window,
        drawn_with(Some("details")),
    );
    check_scene(
        "Workshop, with the details, smallest window",
        10,
        &smallest,
        drawn_with(Some("details")),
    );
    for window in [&first_window as Shape<'_>, &smallest] {
        check_scene(
            "Workshop, an installed item",
            10,
            window,
            |scale, window| {
                let seen = drawn_on(None, Some(INACTIVE))(scale, window);
                assert!(seen.iter().any(|s| s.text == "Unsubscribe…"));
                seen
            },
        );
    }
    check_scene(
        "Workshop, with the filters, smallest window",
        5,
        &smallest,
        drawn_with(Some("filters")),
    );
}
