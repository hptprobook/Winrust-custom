//! Which scene fits what the user is doing, and when to switch to it.

use super::Scene;

/// Seconds without mouse or keyboard after which the user is away.
const AWAY: u32 = 300;
/// A window must stay in front this long before the scene follows it.
const SETTLE: u64 = 3000;

const GAMES: [&str; 14] = [
    "fczf", "fifazf", "leagueclient", "leagueclientux", "league of legends", "valorant-win64-shipping", "cs2", "dota2",
    "gta5", "genshinimpact", "tslgame", "rocketleague", "eldenring", "robloxplayerbeta",
];
const CODE: [&str; 22] = [
    "code", "code - insiders", "cursor", "windsurf", "antigravity", "devenv", "idea64", "pycharm64", "webstorm64", "rider64",
    "clion64", "goland64", "phpstorm64", "studio64", "sublime_text", "notepad++", "zed", "windowsterminal", "wezterm-gui",
    "powershell", "pwsh", "cmd",
];
const MUSIC: [&str; 7] = ["spotify", "foobar2000", "musicbee", "aimp", "itunes", "applemusic", "zingmp3"];
/// Programs that go full screen and are not games.
const NOT_GAMES: [&str; 26] = [
    "chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "browser", "vlc", "mpv", "mpc-hc", "mpc-hc64",
    "potplayermini64", "wmplayer", "video.ui", "microsoft.media.player", "powerpnt", "explorer", "searchhost", "lockapp",
    "applicationframehost", "zoom", "ms-teams", "mstsc", "winapril", "flameshot", "obs64",
];

/// The window in front.
#[derive(Clone, Copy, Debug, Default)]
pub struct Front<'a> {
    /// The program's file name in lower case, without `.exe`.
    pub exe: &'a str,
    /// It covers a whole display, taskbar included.
    pub fullscreen: bool,
    /// Music or a video is playing.
    pub playing: bool,
    /// Seconds since the last mouse or keyboard input.
    pub idle: u32,
}

/// A game: one we know, or a full-screen program that is not something else.
pub fn game(front: &Front) -> bool {
    if front.exe.is_empty() {
        return false;
    }
    let listed = |list: &[&str]| list.contains(&front.exe);
    listed(&GAMES) || front.fullscreen && !listed(&NOT_GAMES) && !listed(&CODE) && !listed(&MUSIC)
}

/// `None` when nothing in particular is going on.
pub fn classify(front: &Front) -> Option<Scene> {
    // first: a game played with a controller looks idle
    if game(front) {
        Some(Scene::Gaming)
    } else if front.idle >= AWAY {
        Some(if front.playing { Scene::Music } else { Scene::Ambient })
    } else if CODE.contains(&front.exe) {
        Some(Scene::Developer)
    } else if MUSIC.contains(&front.exe) {
        Some(Scene::Music)
    } else {
        None
    }
}

/// Follows what is found, and goes back to the user's own scene when there is nothing to follow.
#[derive(Clone, Copy, Debug, Default)]
pub struct Auto {
    seen: Option<Scene>,
    since: u64,
    applied: Option<Scene>,
    own: Option<Scene>,
}

impl Auto {
    /// The scene to switch to now, if any. `current` is the one shown, `now` is in milliseconds.
    pub fn step(&mut self, found: Option<Scene>, current: Scene, now: u64) -> Option<Scene> {
        if found != self.seen {
            (self.seen, self.since) = (found, now);
            return None;
        }
        if now.saturating_sub(self.since) < SETTLE || found == self.applied {
            return None;
        }
        let next = match found {
            Some(scene) => {
                if self.applied.is_none() {
                    self.own = Some(current);
                }
                Some(scene)
            }
            None => self.own,
        };
        self.applied = found;
        next.filter(|&s| s != current)
    }

    /// The user chose a scene: it stays until something else comes to the front.
    pub fn manual(&mut self, scene: Scene) {
        self.own = Some(scene);
        self.applied = self.seen;
    }
}
