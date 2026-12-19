use super::files::{Spot, move_path, rename_file, rewrite_links};
use super::notebook_commands_tests::{page_on_plan, with_page};
use super::notebook_tree_tests::tree;
use super::paste_tests::{CUT, Frame, held_on, keys_on, row_id};
use super::report_tests::alerted;
use super::tests::{app, real};
use gpui::VisualTestContext;
use runtime::test_support::IoPause;
use std::fs;
use std::path::Path;
use testkit::under;

#[test]
fn a_paste_waits_for_a_notebook_still_read_and_a_second_paste_takes_the_first_one_s_place() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    tree(&frame, cx);
    let pause = read_paused(&frame, &work, cx);
    keys_on(&frame, Some(&row_id(&work, "release.org")), CUT, cx);
    let into = |dir: &str| work.join(dir).join("release.org");
    let can = with_page(&frame, cx, |p, cx| p.can_paste(&work.join("hiring"), cx));
    assert!(can, "a paste is offered while the notebook is read");
    keys_on(&frame, Some("folder:hiring"), "secondary-v", cx);
    assert!(work.join("release.org").exists(), "the paste waits");
    keys_on(&frame, Some("folder:meetings"), "secondary-v", cx);
    pause.release();
    cx.run_until_parked();
    assert_eq!(alerted(cx), None);
    assert!(into("meetings").exists(), "the second paste");
    assert!(!into("hiring").exists(), "the first is let go");
}

fn read_paused(frame: &Frame, work: &Path, cx: &mut VisualTestContext) -> IoPause {
    let late = work.join("late.org");
    fs::write(&late, "").unwrap();
    let pause = IoPause::before();
    let notebook = with_page(frame, cx, |p, _| p.notebook().clone());
    let arrivals = runtime::Arrivals {
        files: vec![late],
        ..Default::default()
    };
    notebook.update(cx, |nb, cx| nb.record_arrived(&arrivals, cx));
    cx.run_until_parked();
    assert!(pause.try_take_started(), "the note found is read");
    pause.disarm();
    pause
}

#[test]
fn a_paste_waiting_goes_ahead_only_while_its_cut_is_still_held() {
    for escape in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app();
        let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
        tree(&frame, cx);
        let pause = read_paused(&frame, &work, cx);
        let (release, plan) = (
            row_id(&work, "release.org"),
            row_id(&work, "meetings/plan.org"),
        );
        keys_on(&frame, Some(&release), CUT, cx);
        keys_on(&frame, Some("folder:hiring"), "secondary-v", cx);
        match escape {
            true => keys_on(&frame, Some(&release), "escape", cx),
            false => keys_on(&frame, Some(&plan), CUT, cx),
        }
        pause.release();
        cx.run_until_parked();
        assert!(work.join("release.org").exists(), "{escape}: it stays");
        assert!(!under(&work, "hiring/release.org").exists(), "{escape}");
        assert_eq!(
            held_on(&frame, &plan, cx),
            !escape,
            "{escape}: the new cut stays"
        );
    }
}

#[test]
fn a_move_or_rename_in_a_notebook_still_walking_waits_and_rewrites_links_in_every_note() {
    for rename in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app();
        let (_, _, cx) = page_on_plan(&mut app, &real(&dir));
        let other = real(&dir).join("other");
        fs::create_dir_all(other.join("sub")).unwrap();
        let (alone, late) = (other.join("alone.org"), other.join("late.org"));
        fs::write(&alone, "").unwrap();
        fs::write(&late, "[[file:alone.org]]\n").unwrap();
        let pause = IoPause::before();
        let (root, from) = (other.clone(), alone.clone());
        let moved = cx.update(|_, cx| match rename {
            true => rename_file(root, from, "renamed".into(), true, cx),
            false => {
                let to = Spot::Exact(under(&other, "sub/alone.org"));
                let task = move_path(root, from, to, rewrite_links(), cx);
                cx.spawn(async move |_| task.await.map_err(|e| e.to_string()))
            }
        });
        cx.run_until_parked();
        assert!(pause.try_take_started(), "{rename}: the notebook walks");
        assert!(alone.exists(), "{rename}: the move waits");
        drop(pause);
        cx.run_until_parked();
        let to = cx.update(|_, _| moved.is_ready());
        assert!(to, "{rename}: done");
        let link = match rename {
            true => "[[file:renamed.org]]\n",
            false => "[[file:sub/alone.org]]\n",
        };
        assert_eq!(fs::read_to_string(&late).unwrap(), link, "{rename}");
    }
}
