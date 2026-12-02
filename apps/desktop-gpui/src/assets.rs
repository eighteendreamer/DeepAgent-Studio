use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

/// Embed the existing product resources; no working-directory or network dependency.
pub struct StudioAssets;

// The Kit default bundle omits some full-catalog icons. Embed just those used
// by this page, and keep the default source for Dialog/Button internals.
gpui_kit::assets::icon_assets!(AboutIcons, [CodeXml, Monitor, Cpu, Bot, Database]);
gpui_kit::assets::icon_assets!(SkillsIcons, [Code, Box, PenLine, Terminal, Github, Star]);
gpui_kit::assets::icon_assets!(PluginIcons, [Pause, Play]);
gpui_kit::assets::icon_assets!(KnowledgeIcons, [TriangleAlert, Wrench, StickyNote]);
gpui_kit::assets::icon_assets!(
    AutomationIcons,
    [
        Bell,
        CalendarCheck,
        ChartNoAxesCombined,
        LayoutTemplate,
        MessageSquarePlus
    ]
);
gpui_kit::assets::icon_assets!(
    SettingsIcons,
    [
        ChartColumnIncreasing,
        Sun,
        PawPrint,
        SlidersHorizontal,
        Boxes,
        CircleUser,
        Keyboard,
        Download,
        Server,
        Anchor,
        Link,
        GitBranch,
        Leaf,
        GitFork,
        Archive,
        LogOut
    ]
);
gpui_kit::assets::icon_assets!(
    WorkspaceIcons,
    [
        Puzzle,
        Clock,
        Shapes,
        List,
        Inbox,
        RefreshCw,
        FileArchive,
        PanelLeft,
        PanelRight,
        PanelBottom,
        House,
        SquarePen,
        Search,
        Layers,
        BookOpen,
        Ellipsis,
        Settings,
        ArrowLeft,
        ArrowRight,
        Folder,
        ChevronDown,
        Compass,
        Mic,
        FileText,
        Network,
        MessageSquare,
        SquareTerminal,
        LayoutGrid,
        Plus,
        X,
        ArrowUp,
        Brain,
        Info,
        ImagePlus,
        Upload,
        Save,
        Copy,
        Trash
    ]
);

const FILES: &[(&str, &[u8])] = &[
    (
        "runtime-logos/rust-analyzer.png",
        include_bytes!("../../desktop/src/runtime-logos/rust-analyzer.png"),
    ),
    (
        "runtime-logos/typescript.svg",
        include_bytes!("../../desktop/src/runtime-logos/typescript.svg"),
    ),
    (
        "runtime-logos/pyright.png",
        include_bytes!("../../desktop/src/runtime-logos/pyright.png"),
    ),
    (
        "runtime-logos/eclipse.png",
        include_bytes!("../../desktop/src/runtime-logos/eclipse.png"),
    ),
    (
        "connection-icons/laptop.svg",
        include_bytes!("../assets/connection-icons/laptop.svg"),
    ),
    (
        "connection-icons/server.svg",
        include_bytes!("../assets/connection-icons/server.svg"),
    ),
    (
        "runtime-logos/node.svg",
        include_bytes!("../../desktop/src/runtime-logos/node.svg"),
    ),
    (
        "runtime-logos/python.svg",
        include_bytes!("../../desktop/src/runtime-logos/python.svg"),
    ),
    (
        "runtime-logos/temurin.png",
        include_bytes!("../../desktop/src/runtime-logos/temurin.png"),
    ),
    (
        "runtime-logos/whisper.png",
        include_bytes!("../../desktop/src/runtime-logos/whisper.png"),
    ),
    (
        "runtime-logos/whisper-cpp.jpg",
        include_bytes!("../../desktop/src/runtime-logos/whisper-cpp.jpg"),
    ),
    (
        "runtime-logos/ffmpeg.ico",
        include_bytes!("../../desktop/src/runtime-logos/ffmpeg.ico"),
    ),
    (
        "runtime-logos/pandoc.svg",
        include_bytes!("../../desktop/src/runtime-logos/pandoc.svg"),
    ),
    (
        "runtime-logos/chromium.svg",
        include_bytes!("../../desktop/src/runtime-logos/chromium.svg"),
    ),
    (
        "runtime-logos/libreoffice.png",
        include_bytes!("../../desktop/src/runtime-logos/libreoffice.png"),
    ),
    (
        "providers/deepseek.svg",
        include_bytes!("../../desktop/public/providers/deepseek.svg"),
    ),
    (
        "providers/layso.webp",
        include_bytes!("../../desktop/public/providers/layso.webp"),
    ),
    (
        "avatars/eighteen.png",
        include_bytes!("../../desktop/public/avatars/eighteen.png"),
    ),
    (
        "avatars/designer.png",
        include_bytes!("../../desktop/public/avatars/designer.png"),
    ),
    (
        "support/eighteen-wechat.jpg",
        include_bytes!("../../desktop/public/support/eighteen-wechat.jpg"),
    ),
    (
        "support/eighteen-alipay.jpg",
        include_bytes!("../../desktop/public/support/eighteen-alipay.jpg"),
    ),
    (
        "support/designer-wechat.jpg",
        include_bytes!("../../desktop/public/support/designer-wechat.jpg"),
    ),
    (
        "support/designer-alipay.jpg",
        include_bytes!("../../desktop/public/support/designer-alipay.jpg"),
    ),
];

impl AssetSource for StudioAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = FILES.iter().find(|(name, _)| *name == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        if let Some(bytes) = AboutIcons.load(path)? {
            return Ok(Some(bytes));
        }
        if let Some(bytes) = WorkspaceIcons.load(path)? {
            return Ok(Some(bytes));
        }
        if let Some(bytes) = SettingsIcons.load(path)? {
            return Ok(Some(bytes));
        }
        if let Some(bytes) = SkillsIcons.load(path)? {
            return Ok(Some(bytes));
        }
        if let Some(bytes) = PluginIcons.load(path)? {
            return Ok(Some(bytes));
        }
        if let Some(bytes) = AutomationIcons.load(path)? {
            return Ok(Some(bytes));
        }
        if let Some(bytes) = KnowledgeIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(AboutIcons.list(path)?);
        paths.extend(WorkspaceIcons.list(path)?);
        paths.extend(SettingsIcons.list(path)?);
        paths.extend(SkillsIcons.list(path)?);
        paths.extend(PluginIcons.list(path)?);
        paths.extend(AutomationIcons.list(path)?);
        paths.extend(KnowledgeIcons.list(path)?);
        paths.extend(
            FILES
                .iter()
                .filter(|(name, _)| name.starts_with(path))
                .map(|(name, _)| (*name).into()),
        );
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skills_icons_are_embedded_without_network_or_working_directory() {
        for name in ["code", "box", "pen-line", "terminal", "github", "star"] {
            assert!(
                StudioAssets
                    .load(&format!("icons/{name}.svg"))
                    .unwrap()
                    .is_some(),
                "{name}"
            );
        }
    }
}
