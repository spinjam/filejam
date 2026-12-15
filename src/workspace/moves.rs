//! Dropping onto a folder, and what a move or a rename leaves behind: every
//! tab, history and tree that knew the old path learns the new one.

use std::collections::HashSet;

use gpui::Context;

use crate::{
    fs::{self, Entry},
    remote::{Remote, runtime},
    transfer::Side,
};

use super::{CopyPlan, DraggedFiles, Location, Modal, Workspace, list};

/// A path before and after it moved.
type Move = (String, String);

/// Whether `items` of `dir` could go into `to_dir` on the same computer: not
/// a folder into itself or under itself, and not where they already are.
fn fits(dir: &str, items: &[Entry], to_dir: &str, remote: bool) -> bool {
    to_dir != dir && !holds(dir, items, to_dir, remote)
}

/// Whether `to_dir` is one of the folders in `items`, or under one.
pub(super) fn holds(dir: &str, items: &[Entry], to_dir: &str, remote: bool) -> bool {
    items.iter().any(|item| {
        let path = join(dir, &item.name, remote);
        item.kind.is_dir() && fs::rebase(to_dir, &path, &path, remote).is_some()
    })
}

fn join(dir: &str, name: &str, remote: bool) -> String {
    if remote {
        fs::remote_join(dir, name)
    } else {
        fs::local_join(dir, name)
    }
}

fn parent(path: &str, remote: bool) -> Option<String> {
    if remote {
        fs::remote_parent(path)
    } else {
        fs::local_parent(path)
    }
}

impl DraggedFiles {
    /// Whether dropping on the folder `to_dir` would do anything.
    pub fn fits(&self, location: &Location, to_dir: &str) -> bool {
        self.location != *location
            || fits(
                &self.dir,
                &self.items,
                to_dir,
                matches!(location, Location::Remote(_)),
            )
    }
}

impl Workspace {
    /// Dropped on one folder of pane `onto`, in its list or its tree: moved
    /// there from the same pane, copied there from the other one.
    pub fn drop_into(
        &mut self,
        dragged: &DraggedFiles,
        onto: usize,
        location: Location,
        to_dir: String,
        cx: &mut Context<Self>,
    ) {
        if !dragged.fits(&location, &to_dir) {
            return;
        }
        if dragged.pane != onto || dragged.location != location {
            self.copy_into(dragged, location, to_dir, cx);
            return;
        }
        let remote = matches!(location, Location::Remote(_));
        let moves = dragged
            .items
            .iter()
            .map(|item| {
                (
                    join(&dragged.dir, &item.name, remote),
                    join(&to_dir, &item.name, remote),
                )
            })
            .collect();
        // The moved rows leave the list: keep the cursor by where they went.
        let reveal = (parent(&to_dir, remote).as_ref() == Some(&dragged.dir))
            .then(|| (onto, dragged.dir.clone(), fs::file_name(&to_dir)));
        self.move_paths(location, moves, reveal, false, cx);
    }

    /// Copy into a folder no pane need be showing: list it first, to ask
    /// before anything in it is overwritten.
    fn copy_into(
        &mut self,
        dragged: &DraggedFiles,
        to: Location,
        to_dir: String,
        cx: &mut Context<Self>,
    ) {
        let Some(side) = self.side_at(&to) else {
            self.set_status("Not connected.", true);
            cx.notify();
            return;
        };
        let plan = CopyPlan {
            from: dragged.location.clone(),
            from_dir: dragged.dir.clone(),
            items: dragged.items.clone(),
            to,
            to_dir: to_dir.clone(),
        };
        let task = list(side, to_dir);
        cx.spawn(async move |this, cx| {
            let listed = task.await.unwrap_or_else(|error| Err(error.to_string()));
            this.update(cx, |this, cx| {
                match listed {
                    Err(error) => this.set_status(error, true),
                    Ok(entries) => {
                        let clashes = plan.clashes(&entries);
                        if clashes.is_empty() {
                            this.start_transfer(plan, cx);
                        } else if this.modal.is_some() {
                            this.set_status(
                                format!("Nothing was copied: {}", already_there(&clashes)),
                                true,
                            );
                        } else {
                            this.modal = Some(Modal::Replace { plan, clashes });
                        }
                    }
                }
                cx.notify();
            })
        })
        .detach();
    }

    /// Move or rename on one computer, then bring everything that shows the
    /// paths up to date. `reveal` is the pane, its folder and the name in it
    /// to put the cursor on, which is selected too if `select`.
    pub(super) fn move_paths(
        &mut self,
        location: Location,
        moves: Vec<Move>,
        reveal: Option<(usize, String, String)>,
        select: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(side) = self.side_at(&location) else {
            self.set_status("Not connected.", true);
            cx.notify();
            return;
        };
        let task = runtime().spawn(async move {
            match side {
                Side::Local => tokio::task::spawn_blocking(move || move_local(moves))
                    .await
                    .unwrap_or_else(|error| (Vec::new(), Err(error.to_string()))),
                Side::Remote(remote) => move_remote(&remote, moves).await,
            }
        });
        cx.spawn(async move |this, cx| {
            let (done, result) = task
                .await
                .unwrap_or_else(|error| (Vec::new(), Err(error.to_string())));
            this.update(cx, |this, cx| {
                match result {
                    Err(error) => this.set_status(error, true),
                    Ok(()) => {
                        if let Some((ix, dir, name)) = reveal {
                            let pane = &mut this.panes[ix];
                            if pane.location == location && pane.path == dir {
                                if select {
                                    pane.selected.clear();
                                    pane.selected.insert(name.clone());
                                }
                                pane.reveal = Some(name);
                            }
                        }
                    }
                }
                this.paths_moved(&location, &done, cx);
                cx.notify();
            })
        })
        .detach();
    }

    fn paths_moved(&mut self, location: &Location, moves: &[Move], cx: &mut Context<Self>) {
        if moves.is_empty() {
            return;
        }
        let remote = matches!(location, Location::Remote(_));
        let follow = |path: &mut String| {
            let mut followed = false;
            for (from, to) in moves {
                if let Some(new) = fs::rebase(path, from, to, remote) {
                    *path = new;
                    followed = true;
                }
            }
            followed
        };
        let mut moved_panes = [false; 2];
        for (ix, pane) in self.panes.iter_mut().enumerate() {
            if pane.location == *location {
                moved_panes[ix] = follow(&mut pane.path);
                pane.tree.moved(moves);
            }
            let behind = pane.tabs.iter_mut().flatten();
            let mut histories = vec![&mut pane.back, &mut pane.forward];
            for tab in behind {
                if tab.location == *location {
                    follow(&mut tab.path);
                    tab.tree.moved(moves);
                }
                histories.push(&mut tab.back);
                histories.push(&mut tab.forward);
            }
            for (at, path) in histories.into_iter().flatten() {
                if at == location {
                    follow(path);
                }
            }
        }
        let touched: HashSet<String> = moves
            .iter()
            .flat_map(|(from, to)| [parent(from, remote), parent(to, remote)])
            .flatten()
            .map(|mut dir| {
                follow(&mut dir);
                dir
            })
            .collect();
        self.folders_changed(location, &touched, moved_panes, cx);
    }

    /// List `dirs` again wherever they are shown, in a list or a tree, and
    /// any pane marked in `also`.
    pub(super) fn folders_changed(
        &mut self,
        location: &Location,
        dirs: &HashSet<String>,
        also: [bool; 2],
        cx: &mut Context<Self>,
    ) {
        for (ix, also) in also.into_iter().enumerate() {
            let pane = &mut self.panes[ix];
            for tab in pane.tabs.iter_mut().flatten() {
                if tab.location == *location {
                    tab.tree.relist(dirs);
                }
            }
            if pane.location != *location {
                continue;
            }
            pane.tree.relist(dirs);
            if also || dirs.contains(&pane.path) {
                self.load(ix, cx);
            } else if pane.tree.visible {
                self.list_tree(ix, cx);
            }
        }
    }
}

/// “a”, “b” already exist there.
fn already_there(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("“{name}”")).collect();
    let verb = if names.len() == 1 { "exists" } else { "exist" };
    format!("{} already {verb} there.", quoted.join(", "))
}

/// Refuse the lot if any name is taken, so a clash never leaves half moved.
fn refuse(taken: Vec<String>) -> Result<(), String> {
    if taken.is_empty() {
        Ok(())
    } else {
        Err(already_there(&taken))
    }
}

/// What was moved, and what stopped the rest if anything did.
fn move_local(moves: Vec<Move>) -> (Vec<Move>, Result<(), String>) {
    let taken = moves
        .iter()
        .filter(|(from, to)| fs::local_taken(from, to))
        .map(|(_, to)| fs::file_name(to))
        .collect();
    if let Err(error) = refuse(taken) {
        return (Vec::new(), Err(error));
    }
    let mut done = Vec::new();
    for (from, to) in moves {
        if let Err(error) = fs::local_rename(&from, &to) {
            return (done, Err(error));
        }
        done.push((from, to));
    }
    (done, Ok(()))
}

async fn move_remote(remote: &Remote, moves: Vec<Move>) -> (Vec<Move>, Result<(), String>) {
    let mut taken = Vec::new();
    for (_, to) in &moves {
        if remote.exists(to).await {
            taken.push(fs::file_name(to));
        }
    }
    if let Err(error) = refuse(taken) {
        return (Vec::new(), Err(error));
    }
    let mut done = Vec::new();
    for (from, to) in moves {
        if let Err(error) = remote.rename(&from, &to).await {
            return (done, Err(error));
        }
        done.push((from, to));
    }
    (done, Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::Kind;

    fn entry(name: &str, kind: Kind) -> Entry {
        Entry {
            name: name.into(),
            kind,
            size: 0,
            modified: None,
            mode: None,
        }
    }

    #[test]
    fn a_folder_does_not_fit_in_itself_or_where_it_already_is() {
        for remote in [false, true] {
            let items = [entry("www", Kind::Dir), entry("a.txt", Kind::File)];
            assert!(!fits("/var", &items, "/var", remote), "already there");
            assert!(!fits("/var", &items, "/var/www", remote), "itself");
            assert!(!fits("/var", &items, "/var/www/in", remote), "under itself");
            assert!(fits("/var", &items, "/var/www2", remote));
            assert!(fits("/var", &items, "/", remote));
        }
    }

    #[test]
    fn a_clash_moves_nothing() {
        let scratch = std::env::temp_dir().join(format!("filejam-moves-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(scratch.join("into")).unwrap();
        for name in ["a", "b", "into/b"] {
            std::fs::write(scratch.join(name), name).unwrap();
        }
        let path = |name: &str| scratch.join(name).to_string_lossy().into_owned();
        let a = (path("a"), path("into/a"));
        let b = (path("b"), path("into/b"));

        let (done, result) = move_local(vec![a.clone(), b]);
        assert!(done.is_empty());
        assert_eq!(result.unwrap_err(), "“b” already exists there.");
        assert!(scratch.join("a").exists());
        assert_eq!(std::fs::read(scratch.join("into/b")).unwrap(), b"into/b");

        let (done, result) = move_local(vec![a.clone()]);
        assert_eq!((done, result), (vec![a], Ok(())));
        assert!(!scratch.join("a").exists());
        assert!(scratch.join("into/a").exists());
        let _ = std::fs::remove_dir_all(&scratch);
    }
}
