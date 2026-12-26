//! All that the game wants from Steam: achievements, and sharing things
//! through the Workshop. A folder can stand in for it, so that all of this can
//! be tried without Steam and without anybody seeing it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Something to put into the Workshop.
#[derive(Clone, Debug, PartialEq)]
pub struct Parcel {
    /// The number it has there, if it was shared before.
    pub id: Option<u64>,
    pub title: String,
    /// What it is, to search for.
    pub tag: String,
    /// Everything in this folder.
    pub folder: PathBuf,
    pub picture: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// It has a number now. If it says so, others see it only after the player
    /// has agreed to Steam's terms, on the page of the parcel.
    Shared { title: String, tag: String, id: u64, terms: bool },
    Failed { title: String, why: String },
}

enum Reply {
    /// There is a place for this parcel, and it can be filled.
    #[cfg_attr(not(feature = "real"), allow(dead_code))]
    Place(Parcel, u64, bool),
    News(News),
}

pub struct Steam {
    with: With,
    /// Answers of Steam. They are only written down when they come, because
    /// asking for the next thing at that moment would wait forever.
    replies: Arc<Mutex<Vec<Reply>>>,
}

enum With {
    #[cfg(feature = "real")]
    Real(steamworks::Client),
    Folder(PathBuf),
}

impl Steam {
    /// Only works if Steam runs, and has started the game or finds its number
    /// in `steam_appid.txt`.
    pub fn start() -> Result<Self, String> {
        #[cfg(feature = "real")]
        return steamworks::Client::init().map(|c| Self { with: With::Real(c), replies: Arc::default() }).map_err(|e| e.to_string());
        #[cfg(not(feature = "real"))]
        Err("This build is without Steam.".into())
    }

    /// Everything goes into this folder and comes from there.
    pub fn pretend(folder: PathBuf) -> Self {
        Self { with: With::Folder(folder), replies: Arc::default() }
    }

    /// Whether the player sees Steam's own messages.
    pub fn is_real(&self) -> bool {
        !matches!(self.with, With::Folder(_))
    }

    /// Once in every frame.
    pub fn tick(&self) -> Vec<News> {
        #[cfg(feature = "real")]
        if let With::Real(c) = &self.with {
            c.run_callbacks();
        }
        let all = std::mem::take(&mut *self.replies.lock().unwrap());
        all.into_iter().filter_map(|r| match r {
            Reply::News(n) => Some(n),
            Reply::Place(p, id, terms) => {
                self.fill(p, id, terms);
                None
            }
        }).collect()
    }

    /// An achievement, by its name in Steam's list. Twice does no harm.
    pub fn unlock(&self, names: &[&str]) {
        match &self.with {
            #[cfg(feature = "real")]
            With::Real(c) => {
                let stats = c.user_stats();
                let done = names.iter().filter(|n| stats.achievement(n).set().is_ok()).count();
                if done > 0 {
                    _ = stats.store_stats();
                }
            }
            With::Folder(f) => {
                _ = std::fs::create_dir_all(f).and_then(|_| std::fs::write(f.join("achievements.txt"), names.join("\n")));
            }
        }
    }

    /// Everybody can see it afterwards. The answer comes from `tick`.
    pub fn share(&self, p: Parcel) {
        if let Some(id) = p.id {
            return self.fill(p, id, false);
        }
        match &self.with {
            #[cfg(feature = "real")]
            With::Real(c) => {
                let replies = self.replies.clone();
                c.ugc().create_item(c.utils().app_id(), steamworks::FileType::Community, move |r| {
                    let reply = match r {
                        Ok((id, terms)) => Reply::Place(p, id.0, terms),
                        Err(e) => Reply::News(News::Failed { title: p.title, why: e.to_string() }),
                    };
                    replies.lock().unwrap().push(reply);
                });
            }
            With::Folder(f) => {
                let id = (1..).find(|n| !f.join(n.to_string()).exists()).unwrap();
                self.fill(p, id, false);
            }
        }
    }

    fn fill(&self, p: Parcel, id: u64, terms: bool) {
        let replies = self.replies.clone();
        match &self.with {
            #[cfg(feature = "real")]
            With::Real(c) => {
                let mut u = c.ugc().start_item_update(c.utils().app_id(), steamworks::PublishedFileId(id)).title(&p.title).content_path(&p.folder).tags(vec![p.tag.as_str()], false);
                if let Some(f) = &p.picture {
                    u = u.preview_path(f);
                }
                // One that was shared before stays as visible as the player made it.
                if p.id.is_none() {
                    u = u.visibility(steamworks::PublishedFileVisibility::Public);
                }
                u.submit(None, move |r| {
                    let news = match r {
                        Ok((id, more)) => News::Shared { title: p.title, tag: p.tag, id: id.0, terms: terms || more },
                        Err(e) => News::Failed { title: p.title, why: e.to_string() },
                    };
                    replies.lock().unwrap().push(Reply::News(news));
                });
            }
            With::Folder(f) => {
                let news = match copy(&p.folder, &f.join(id.to_string())) {
                    Ok(()) => News::Shared { title: p.title, tag: p.tag, id, terms },
                    Err(e) => News::Failed { title: p.title, why: e.to_string() },
                };
                replies.lock().unwrap().push(Reply::News(news));
            }
        }
    }

    /// The folders of everything that the player subscribed to and that has
    /// arrived.
    pub fn parcels(&self) -> Vec<PathBuf> {
        let mut all: Vec<PathBuf> = match &self.with {
            #[cfg(feature = "real")]
            With::Real(c) => {
                let shop = c.ugc();
                shop.subscribed_items(false).into_iter().filter_map(|i| Some(shop.item_install_info(i)?.folder.into())).collect()
            }
            With::Folder(f) => std::fs::read_dir(f).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect(),
        };
        all.sort();
        all
    }

    /// Opens the page of a parcel, above the game.
    pub fn show(&self, id: u64) {
        match &self.with {
            #[cfg(feature = "real")]
            With::Real(c) => c.friends().activate_game_overlay_to_web_page(&format!("steam://url/CommunityFilePage/{id}")),
            With::Folder(_) => _ = id,
        }
    }
}

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        if e.file_type()?.is_dir() { copy(&e.path(), &to.join(e.file_name()))? } else { _ = std::fs::copy(e.path(), to.join(e.file_name()))? }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_parcel_comes_back() {
        let dir = std::env::temp_dir().join(format!("trackgame-steam-{}", std::process::id()));
        let from = dir.join("from");
        std::fs::create_dir_all(from.join("cities")).unwrap();
        std::fs::write(from.join("cities/A.json"), "a").unwrap();
        let s = Steam::pretend(dir.join("shop"));
        assert!(s.tick().is_empty() && s.parcels().is_empty());
        let mut p = Parcel { id: None, title: "A".into(), tag: "City".into(), folder: from.clone(), picture: None };
        s.share(p.clone());
        assert_eq!(s.tick(), [News::Shared { title: "A".into(), tag: "City".into(), id: 1, terms: false }]);
        // The same place again, and not a second one.
        std::fs::write(from.join("cities/A.json"), "b").unwrap();
        p.id = Some(1);
        s.share(p.clone());
        s.tick();
        let all = s.parcels();
        assert_eq!((all.len(), std::fs::read_to_string(all[0].join("cities/A.json")).unwrap()), (1, "b".into()));
        p.folder = dir.join("nowhere");
        s.share(p);
        assert!(matches!(s.tick()[..], [News::Failed { .. }]));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
