//! Which programs Axel Keys works in. Names are executable names in lower case, without `.exe`.

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Class {
    Normal,
    Code,
    Passwords,
    /// Remote desktops and system dialogs: the keys belong to another machine or to Windows.
    Remote,
    Game,
}

const CODE: &[&str] = &[
    "code",
    "code - insiders",
    "cursor",
    "windsurf",
    "devenv",
    "idea64",
    "pycharm64",
    "webstorm64",
    "clion64",
    "rustrover64",
    "goland64",
    "phpstorm64",
    "rider64",
    "datagrip64",
    "studio64",
    "sublime_text",
    "notepad++",
    "gvim",
    "nvim-qt",
    "zed",
    "windowsterminal",
    "cmd",
    "powershell",
    "powershell_ise",
    "pwsh",
    "conhost",
    "openconsole",
    "mintty",
    "wezterm-gui",
    "alacritty",
    "putty",
    "kitty",
    "mobaxterm",
    "xshell",
    "tabby",
    "hyper",
    "warp",
    "eclipse",
    "qtcreator",
    "arduino ide",
    "dbeaver",
    "ssms",
    "godot",
    "unity",
    "unrealeditor",
    "blender",
];
const PASSWORDS: &[&str] = &[
    "keepass",
    "keepassxc",
    "bitwarden",
    "1password",
    "dashlane",
    "lastpass",
    "enpass",
    "nordpass",
    "proton pass",
    "protonpass",
    "roboform",
    "keeperpasswordmanager",
    "authy desktop",
    "kaspersky password manager",
    "kpm",
    "stickypassword",
    "passwarden",
    "multipassword",
    "buttercup",
    "pwsafe",
];
const REMOTE: &[&str] = &[
    "mstsc",
    "msrdc",
    "anydesk",
    "teamviewer",
    "parsecd",
    "rustdesk",
    "vmware",
    "vmware-view",
    "vmconnect",
    "virtualboxvm",
    "moonlight",
    "lockapp",
    "logonui",
    "consent",
    "credentialuibroker",
];
/// Programs that go full screen without being games.
const NOT_GAMES: &[&str] = &[
    "chrome",
    "msedge",
    "firefox",
    "browser",
    "opera",
    "brave",
    "vivaldi",
    "arc",
    "zen",
    "explorer",
    "telegram",
    "discord",
    "slack",
    "teams",
    "ms-teams",
    "zoom",
    "whatsapp",
    "winword",
    "excel",
    "powerpnt",
    "onenote",
    "outlook",
    "notion",
    "obsidian",
    "vlc",
    "mpc-hc64",
    "mpv",
    "potplayermini64",
    "applicationframehost",
    "photoshop",
    "figma",
    "spotify",
    "acrobat",
    "claude",
    "chatgpt",
    "searchhost",
    "startmenuexperiencehost",
    "shellexperiencehost",
    "obs64",
    "axelkeys",
];
const GAME_FOLDERS: &[&str] = &[
    "\\steamapps\\common\\",
    "\\epic games\\",
    "\\riot games\\",
    "\\xboxgames\\",
    "\\gog games\\",
    "\\ubisoft game launcher\\games\\",
    "\\ea games\\",
    "\\battle.net\\games\\",
    "\\rockstar games\\",
    "\\wargaming\\",
    "\\.minecraft\\",
    "\\roblox\\",
];
/// Windows of game engines.
const GAME_WINDOWS: &[&str] = &[
    "unitywndclass",
    "unrealwindow",
    "unrealwindowclass",
    "launchunrealuwindowsclient",
    "valve001",
    "sdl_app",
    "glfw30",
    "lwjgl",
    "yygamemakeryy",
    "cryengine",
    "sfml_window",
    "ue4",
    "grcwindow",
    "engine",
    "gdkgldisplaywindow",
    "warframe",
    "riotwindowclass",
    "osuwindow",
];
/// Files that only games keep next to their program.
const GAME_FILES: &[&str] = &[
    "unityplayer.dll",
    "gameassembly.dll",
    "steam_api64.dll",
    "steam_api.dll",
    "steam_appid.txt",
    "eossdk-win64-shipping.dll",
    "galaxy64.dll",
    "bink2w64.dll",
    "binkw32.dll",
    "gameoverlayrenderer64.dll",
    "nvngx_dlss.dll",
    "physx3_x64.dll",
    "data.win",
    "easyanticheat",
    "battleye",
];

/// Whether a window over the whole screen belongs to a game: by the engine that made it, by the
/// files next to the program, or by the folder it was put in.
pub fn plays(path: &str, window: &str) -> bool {
    let p = path.to_lowercase();
    if GAME_WINDOWS.contains(&window.to_lowercase().as_str())
        || ["\\games\\", "\\игры\\", "\\game\\"].iter().any(|d| p.contains(d))
    {
        return true;
    }
    let Some(dir) = std::path::Path::new(path).parent().filter(|d| !d.as_os_str().is_empty()) else { return false };
    GAME_FILES.iter().any(|f| dir.join(f).exists())
}

/// Windows of engines that hardly anything but games is made with. `SDL_app`, `GLFW30` and the
/// like belong to ordinary programs too, so in a window they prove nothing by themselves.
const CERTAIN_WINDOWS: &[&str] = &[
    "unitywndclass",
    "unrealwindow",
    "unrealwindowclass",
    "launchunrealuwindowsclient",
    "valve001",
    "lwjgl",
    "yygamemakeryy",
    "cryengine",
    "grcwindow",
    "riotwindowclass",
    "osuwindow",
];

/// Whether the window in front belongs to a game. `whole`: it covers the screen. Without that only
/// what is certain counts: an ordinary program must never turn into a game.
pub fn plays_window(path: &str, window: &str, whole: bool) -> bool {
    if whole && plays(path, window) {
        return true;
    }
    let n = name_of(path);
    let n = n.as_str();
    if CODE.contains(&n) || NOT_GAMES.contains(&n) || LAUNCHERS.contains(&n) {
        return false;
    }
    let (p, w) = (path.to_lowercase(), window.to_lowercase());
    // Minecraft: the Java one is a window of its drawing library, the other one has its own name.
    CERTAIN_WINDOWS.contains(&w.as_str())
        || matches!(n, "javaw" | "java") && matches!(w.as_str(), "glfw30" | "lwjgl")
        || n == "minecraft.windows"
        || GAME_FOLDERS.iter().any(|g| p.contains(g))
        || std::path::Path::new(path).parent().filter(|d| !d.as_os_str().is_empty()).is_some_and(|d| d.join("UnityPlayer.dll").exists())
}

const LAUNCHERS: &[&str] =
    &["epicgameslauncher", "riotclientservices", "riotclientux", "steam", "steamwebhelper", "minecraft", "minecraftlauncher"];

/// `C:\...\Telegram.exe` -> `telegram`
pub fn name_of(path: &str) -> String {
    let n = path.rsplit('\\').next().unwrap_or(path).to_lowercase();
    n.strip_suffix(".exe").unwrap_or(&n).to_string()
}

/// `game`: it covers the screen and `plays` knows it, or Windows says that a game is running.
pub fn classify(path: &str, game: bool) -> Class {
    let p = path.to_lowercase();
    let n = name_of(path);
    let n = n.as_str();
    if PASSWORDS.contains(&n) {
        Class::Passwords
    } else if CODE.contains(&n) {
        Class::Code
    } else if REMOTE.contains(&n) {
        Class::Remote
    } else if LAUNCHERS.contains(&n) || NOT_GAMES.contains(&n) {
        Class::Normal
    } else if game || GAME_FOLDERS.iter().any(|g| p.contains(g)) {
        Class::Game
    } else {
        Class::Normal
    }
}

/// Is the program on when the person has not decided otherwise?
pub fn on_by_default(c: Class) -> bool {
    c == Class::Normal
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classes() {
        assert_eq!(classify(r"C:\Users\x\AppData\Roaming\Telegram Desktop\Telegram.exe", false), Class::Normal);
        assert_eq!(classify(r"C:\Program Files\Google\Chrome\Application\chrome.exe", true), Class::Normal);
        assert_eq!(
            classify(r"D:\SteamLibrary\steamapps\common\dota 2 beta\game\bin\win64\dota2.exe", false),
            Class::Game
        );
        assert_eq!(classify(r"D:\Games\thing.exe", plays(r"D:\Games\thing.exe", "x")), Class::Game);
        // An ordinary program may take the whole screen; an engine's window may not.
        let writer = r"C:\Program Files\Writer\writer.exe";
        assert_eq!(classify(writer, plays(writer, "Qt6WindowIcon")), Class::Normal);
        assert_eq!(classify(writer, plays(writer, "UnrealWindow")), Class::Game);
        assert_eq!(classify(r"C:\x\KeePassXC.exe", false), Class::Passwords);
        assert_eq!(classify(r"C:\x\kpm.exe", false), Class::Passwords);
        assert_eq!(classify(r"C:\x\Code.exe", false), Class::Code);
    }

    #[test]
    fn minecraft_in_a_window_is_a_game() {
        let window = |path: &str, class: &str| classify(path, plays_window(path, class, false));
        let java = r"C:\Program Files (x86)\Minecraft Launcher\runtime\java-runtime-delta\bin\javaw.exe";
        assert_eq!(window(java, "GLFW30"), Class::Game);
        assert_eq!(window(java, "LWJGL"), Class::Game);
        // Other programs written in Java are not games.
        assert_eq!(window(java, "SunAwtFrame"), Class::Normal);
        let bedrock = r"C:\Program Files\WindowsApps\Microsoft.MinecraftUWP_1.21\Minecraft.Windows.exe";
        assert_eq!(window(bedrock, "ApplicationFrameWindow"), Class::Game);
        assert_eq!(window(r"C:\XboxGames\Minecraft Launcher\Content\Minecraft.exe", "Chrome_WidgetWin_0"), Class::Normal);
    }

    #[test]
    fn in_a_window_only_what_is_certain_is_a_game() {
        let window = |path: &str, class: &str| plays_window(path, class, false);
        // Ordinary programs made with libraries that games use too.
        for class in ["SDL_app", "GLFW30", "engine", "SFML_Window", "Qt6WindowIcon"] {
            assert!(!window(r"C:\Tools\scrcpy\scrcpy.exe", class), "{class}");
        }
        // A folder the person named so may hold anything.
        assert!(!window(r"D:\Games\notes.exe", "Notes"));
        assert!(window(r"D:\Stuff\thing.exe", "UnityWndClass") && window(r"D:\Stuff\thing.exe", "Valve001"));
        // Editors and launchers stay themselves whatever draws them.
        assert!(!window(r"C:\UE\UnrealEditor.exe", "UnrealWindow"));
        assert!(!window(r"C:\Epic Games\Launcher\EpicGamesLauncher.exe", "UnrealWindow"));
        // On the whole screen everything counts as before.
        assert!(plays_window(r"D:\Games\thing.exe", "x", true) && plays_window(r"D:\x\thing.exe", "SDL_app", true));
    }
}
