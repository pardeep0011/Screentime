//! Friendly names + macOS-style categories for common Windows apps.
//! Anything not listed falls back to a prettified file name in "Other".
//! Users can override categories from the dashboard (stored in categories.tsv).

pub const CATEGORIES: &[&str] = &[
    "Productivity & Finance",
    "Social",
    "Entertainment",
    "Creativity",
    "Information & Reading",
    "Games",
    "Utilities",
    "Other",
];

const P: &str = "Productivity & Finance";
const S: &str = "Social";
const E: &str = "Entertainment";
const C: &str = "Creativity";
const R: &str = "Information & Reading";
const G: &str = "Games";
const U: &str = "Utilities";

static KNOWN: &[(&str, &str, &str)] = &[
    // Browsers (macOS files Safari under Information & Reading)
    ("chrome.exe", "Google Chrome", R),
    ("msedge.exe", "Microsoft Edge", R),
    ("firefox.exe", "Firefox", R),
    ("brave.exe", "Brave", R),
    ("opera.exe", "Opera", R),
    ("vivaldi.exe", "Vivaldi", R),
    ("arc.exe", "Arc", R),
    // Productivity
    ("code.exe", "VS Code", P),
    ("devenv.exe", "Visual Studio", P),
    ("idea64.exe", "IntelliJ IDEA", P),
    ("pycharm64.exe", "PyCharm", P),
    ("studio64.exe", "Android Studio", P),
    ("webstorm64.exe", "WebStorm", P),
    ("clion64.exe", "CLion", P),
    ("rustrover64.exe", "RustRover", P),
    ("sublime_text.exe", "Sublime Text", P),
    ("notepad++.exe", "Notepad++", P),
    ("notepad.exe", "Notepad", P),
    ("winword.exe", "Word", P),
    ("excel.exe", "Excel", P),
    ("powerpnt.exe", "PowerPoint", P),
    ("onenote.exe", "OneNote", P),
    ("outlook.exe", "Outlook", P),
    ("olk.exe", "Outlook", P),
    ("acrord32.exe", "Adobe Acrobat", P),
    ("notion.exe", "Notion", P),
    ("obsidian.exe", "Obsidian", P),
    ("windowsterminal.exe", "Terminal", P),
    ("wt.exe", "Terminal", P),
    ("powershell.exe", "PowerShell", P),
    ("pwsh.exe", "PowerShell", P),
    ("cmd.exe", "Command Prompt", P),
    ("github desktop.exe", "GitHub Desktop", P),
    ("postman.exe", "Postman", P),
    ("slack.exe", "Slack", P),
    ("teams.exe", "Microsoft Teams", P),
    ("ms-teams.exe", "Microsoft Teams", P),
    ("zoom.exe", "Zoom", P),
    ("anydesk.exe", "AnyDesk", P),
    // Social
    ("whatsapp.exe", "WhatsApp", S),
    ("telegram.exe", "Telegram", S),
    ("discord.exe", "Discord", S),
    ("signal.exe", "Signal", S),
    ("skype.exe", "Skype", S),
    ("instagram.exe", "Instagram", S),
    ("facebook.exe", "Facebook", S),
    ("twitter.exe", "X", S),
    // Entertainment
    ("spotify.exe", "Spotify", E),
    ("vlc.exe", "VLC", E),
    ("netflix.exe", "Netflix", E),
    ("primevideo.exe", "Prime Video", E),
    ("wmplayer.exe", "Windows Media Player", E),
    ("music.ui.exe", "Media Player", E),
    ("video.ui.exe", "Movies & TV", E),
    ("mpc-hc64.exe", "MPC-HC", E),
    ("potplayermini64.exe", "PotPlayer", E),
    // Creativity
    ("photoshop.exe", "Photoshop", C),
    ("illustrator.exe", "Illustrator", C),
    ("afterfx.exe", "After Effects", C),
    ("premiere pro.exe", "Premiere Pro", C),
    ("figma.exe", "Figma", C),
    ("blender.exe", "Blender", C),
    ("canva.exe", "Canva", C),
    ("obs64.exe", "OBS Studio", C),
    ("davinciresolve.exe", "DaVinci Resolve", C),
    ("audacity.exe", "Audacity", C),
    ("mspaint.exe", "Paint", C),
    // Reading
    ("kindle.exe", "Kindle", R),
    ("sumatrapdf.exe", "SumatraPDF", R),
    // Games
    ("steam.exe", "Steam", G),
    ("epicgameslauncher.exe", "Epic Games", G),
    ("valorant-win64-shipping.exe", "Valorant", G),
    ("minecraft.exe", "Minecraft", G),
    ("javaw.exe", "Java app", G),
    ("riotclientservices.exe", "Riot Client", G),
    // Utilities
    ("explorer.exe", "File Explorer", U),
    ("taskmgr.exe", "Task Manager", U),
    ("systemsettings.exe", "Settings", U),
    ("calculatorapp.exe", "Calculator", U),
    ("snippingtool.exe", "Snipping Tool", U),
    ("7zfm.exe", "7-Zip", U),
    ("winrar.exe", "WinRAR", U),
    ("mmc.exe", "Management Console", U),
    ("regedit.exe", "Registry Editor", U),
    ("screentime.exe", "Screen Time", U),
];

/// Vivid, clearly different colors handed out to apps in order, so two apps
/// never share a color until more than this many apps are in use.
pub const PALETTE: &[u32] = &[
    0x0a84ff, 0xff9f0a, 0x30d158, 0xff375f, 0xbf5af2, 0x40c8e0, 0xffd60a, 0x5e5ce6, 0xff6b3d,
    0x00c7be, 0xa2d729, 0xf2548d, 0x8a7bff, 0x34c759,
];

/// Familiar brand colors for popular apps (so Spotify is green, etc.).
pub fn brand_color(exe: &str) -> Option<u32> {
    Some(match exe {
        "chrome.exe" => 0xea4335,
        "msedge.exe" => 0x2dbdb6,
        "firefox.exe" => 0xff7139,
        "code.exe" => 0x1f9cf0,
        "devenv.exe" => 0x8661c5,
        "winword.exe" => 0x2b7cd3,
        "excel.exe" => 0x21a366,
        "powerpnt.exe" => 0xd24726,
        "outlook.exe" | "olk.exe" => 0x0078d4,
        "onenote.exe" => 0x9b4fd0,
        "teams.exe" | "ms-teams.exe" => 0x7b83eb,
        "slack.exe" => 0xe01e5a,
        "zoom.exe" => 0x2d8cff,
        "whatsapp.exe" => 0x25d366,
        "telegram.exe" => 0x2aabee,
        "discord.exe" => 0x5865f2,
        "spotify.exe" => 0x1db954,
        "vlc.exe" => 0xff8800,
        "steam.exe" => 0x66c0f4,
        "photoshop.exe" => 0x31a8ff,
        "illustrator.exe" => 0xff9a00,
        "premiere pro.exe" => 0x9999ff,
        "figma.exe" => 0xf24e1e,
        "blender.exe" => 0xea7600,
        "explorer.exe" => 0xffc83d,
        "notepad.exe" => 0x4ea0d8,
        "obsidian.exe" => 0x8b6cef,
        "notion.exe" => 0xb0b0b0,
        _ => return None,
    })
}

pub fn is_category(c: &str) -> bool {
    CATEGORIES.contains(&c)
}

/// (display name, built-in category) for an exe file name (already lower-case).
pub fn builtin(exe: &str) -> (String, &'static str) {
    if let Some((_, n, c)) = KNOWN.iter().find(|(e, _, _)| *e == exe) {
        return (n.to_string(), c);
    }
    (prettify(exe), "Other")
}

fn prettify(exe: &str) -> String {
    let stem = exe.strip_suffix(".exe").unwrap_or(exe);
    let mut out = String::with_capacity(stem.len());
    let mut up = true;
    for ch in stem.chars() {
        if ch == '_' || ch == '-' || ch == '.' {
            out.push(' ');
            up = true;
        } else if up {
            out.extend(ch.to_uppercase());
            up = false;
        } else {
            out.push(ch);
        }
    }
    if out.is_empty() {
        exe.to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(builtin("chrome.exe").0, "Google Chrome");
        assert_eq!(builtin("my_cool-app.exe").0, "My Cool App");
        assert_eq!(builtin("zzz.exe").1, "Other");
    }
}
