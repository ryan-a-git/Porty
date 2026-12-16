use gpui::{Image, ImageFormat, ImageSource};
use std::{fs, path::Path, sync::Arc};

pub fn find(dir: &Path) -> Option<ImageSource> {
    for folder in [
        "app/build",
        "build",
        "src-tauri/icons",
        "public",
        "app",
        "src/app",
        "static",
        "assets",
        "src/assets",
        "",
        "resources",
        "public/icons",
        "src",
        "images",
    ] {
        let base = dir.join(folder);
        if !base.is_dir() {
            continue;
        }
        for name in [
            "apple-touch-icon.png",
            "icon.png",
            "icon.svg",
            "favicon.svg",
            "favicon.png",
            "favicon-32x32.png",
            "android-chrome-192x192.png",
            "128x128.png",
            "logo.svg",
            "logo.png",
            "favicon.ico",
            "icon.ico",
        ] {
            let file = base.join(name);
            if file.is_file() {
                return Some(file.into());
            }
        }
    }
    for folder in [
        "src/components",
        "components",
        "src/components/brand",
        "src/components/ui",
    ] {
        let base = dir.join(folder);
        if !base.is_dir() {
            continue;
        }
        for file in [
            "wordmark.tsx",
            "logo.tsx",
            "Logo.tsx",
            "brand-mark.tsx",
            "app-icon.tsx",
        ] {
            let file = base.join(file);
            if !file
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() < 128 * 1024)
            {
                continue;
            }
            if let Ok(source) = fs::read_to_string(file)
                && let Some(svg) = static_mark(&source)
            {
                return Some(
                    Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes())).into(),
                );
            }
        }
    }
    None
}

// Read static SVG geometry only. Never evaluate JSX or import a project's dependencies.
fn static_mark(source: &str) -> Option<String> {
    let svg = source.split_once("<svg")?.1.split_once("</svg>")?.0;
    let (attrs, body) = svg.split_once('>')?;
    let view = attrs.split_once("viewBox=\"")?.1.split_once('"')?.0;
    let dims = view
        .split_whitespace()
        .map(str::parse::<f32>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if dims.len() != 4 || dims[2] != dims[3] || dims[2] <= 0. {
        return None;
    }
    if body.contains(['{', '}'])
        || ["href", "url(", "<script", "<image", "<foreignObject"]
            .iter()
            .any(|key| body.contains(key))
    {
        return None;
    }
    let body = body
        .replace("className=\"fill-primary\"", "fill=\"#192339\"")
        .replace(
            "className=\"fill-none stroke-primary-foreground\"",
            "fill=\"none\" stroke=\"#fafbff\"",
        )
        .replace("strokeWidth", "stroke-width")
        .replace("strokeLinecap", "stroke-linecap")
        .replace("strokeLinejoin", "stroke-linejoin")
        .replace("fillRule", "fill-rule")
        .replace("clipRule", "clip-rule")
        .replace("currentColor", "#f4f6ff");
    Some(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96" viewBox="{view}">{body}</svg>"#
    ))
}
