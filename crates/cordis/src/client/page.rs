//! Host page generation for client halves.
//!
//! The page is an opaque-origin iframe: the bridge, slot catalog and frame
//! config are inlined, every interpolated value is escaped so it cannot close
//! the surrounding script element, and in asset mode the entry is fetched from
//! the capability-addressed route instead of being inlined.

use super::{BRIDGE_JS, ClientHalf, FrameMode, FrameSpec, PageRuntime, SLOT_CATALOG_JSON};

/// Renders the sandboxed iframe host page for one client half.
///
/// Both the bridge and the bundle are inlined: the frame runs with an opaque
/// origin (`sandbox="allow-scripts"` without `allow-same-origin`), so it cannot
/// fetch the bundle with the shell's token and `'self'` does not match. The
/// bundle is base64-encoded into the page and imported from a blob URL, which
/// keeps the frame network-free — the CSP below allows no requests at all.
///
/// `spec` becomes `window.__DSHR_FRAME__`, the bridge's v1.2 frame config.
#[must_use]
pub fn host_page(
    half: &ClientHalf,
    bundle: &[u8],
    spec: &FrameSpec,
    runtime: PageRuntime<'_>,
) -> String {
    use base64::Engine as _;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bundle);
    page(
        half,
        spec,
        &format!(
            "URL.createObjectURL(new Blob([Uint8Array.from(atob(\"{encoded}\"), (char) => char.charCodeAt(0))], {{ type: \"text/javascript\" }}))"
        ),
        true,
        runtime,
    )
}

/// Host page for a multi-file bundle.
///
/// The entry is fetched from the capability-addressed asset route, so its
/// relative imports and dynamic chunks resolve against that URL; the CSP for
/// this page allows scripts from that origin only, and no other network.
#[must_use]
pub fn host_page_assets(
    half: &ClientHalf,
    asset_base: &str,
    spec: &FrameSpec,
    runtime: PageRuntime<'_>,
) -> String {
    let base = js_string(asset_base);
    let entry = js_string(&half.entry);
    page(
        half,
        spec,
        &format!("({base} + \"/\" + encodeURI({entry}).replace(/^\\.\\//, \"\"))"),
        false,
        runtime,
    )
}

/// The frame config object as embedded into the page. Field order matters only
/// for readability; the bridge reads it by key.
#[derive(serde::Serialize)]
struct FrameConfig<'a> {
    plugin: &'a str,
    frame: &'a str,
    mode: FrameMode,
    slot: &'a str,
    id: &'a str,
    context: &'a str,
    #[serde(rename = "ownerProps")]
    owner_props: &'a str,
    theme: &'a str,
}

fn page(
    half: &ClientHalf,
    spec: &FrameSpec,
    url_expression: &str,
    revoke: bool,
    runtime: PageRuntime<'_>,
) -> String {
    let name = js_string(&half.name);
    let theme_value = if spec.theme == "light" {
        "light"
    } else {
        "dark"
    };
    let theme = js_string(theme_value);
    let revoke = if revoke {
        "URL.revokeObjectURL(url);"
    } else {
        ""
    };
    // The bridge config is a JSON object (not a JS literal) and `context` stays
    // a JSON string inside it; `<` is escaped so no value can close the tag.
    let slot_meta = escape_script(SLOT_CATALOG_JSON);
    let frame_config = escape_script(
        &serde_json::to_string(&FrameConfig {
            plugin: &half.name,
            frame: &spec.frame,
            mode: spec.mode,
            slot: &spec.slot,
            id: &spec.id,
            context: &spec.context,
            owner_props: &spec.owner_props,
            theme: theme_value,
        })
        .unwrap_or_default(),
    );
    // The shared host module table (tier B) is one versioned, cached artifact the
    // frame loads from the server origin; it runs before the plugin's own runtime
    // so the plugin can override or extend entries.
    let shared_script = runtime.shared.map_or_else(String::new, |url| {
        format!(
            "<script src=\"{}\" data-dshr-shared-runtime=\"1\"></script>\n",
            html_attribute(url)
        )
    });
    // The plugin's own runtime script runs before the bundle. It is raw JS from
    // the plugin package; callers reject a payload containing `</script>` so it
    // cannot escape the script element.
    let runtime_script = runtime.plugin.map_or_else(String::new, |source| {
        format!(
            "<script>\n/* dshr plugin runtime (dsh.client.runtime): may publish window.__DSHR_MODULES__ */\n{}\n</script>\n",
            String::from_utf8_lossy(source)
        )
    });
    format!(
        r#"<!doctype html>
<html lang="en" data-theme={theme}>
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>dshr plugin</title>
<style>
  :root {{ color-scheme: dark; --dshr-fg: #e6e6e6; --dshr-muted: #9b9b9b; --dshr-bg: transparent; }}
  :root[data-theme="light"] {{ color-scheme: light; --dshr-fg: #1c1c1c; --dshr-muted: #5a5a5a; }}
  html, body {{ margin: 0; padding: 0; background: var(--dshr-bg); color: var(--dshr-fg);
    font: 14px/1.45 -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; }}
  #dshr-slot-root {{ padding: 12px 14px; }}
  #dshr-slot-root > * {{ max-width: 100%; }}
</style>
</head>
<body>
<script>window.__DSHR_PLUGIN__ = {name};</script>
<script>window.__DSHR_FRAME__ = {frame_config};</script>
<script>window.__DSHR_SLOT_META__ = {slot_meta};</script>
<script>
{BRIDGE_JS}
</script>
{shared_script}{runtime_script}
<script type="module">
const url = {url_expression};

// `require` stand-in for bundles built against the reference module table.
// The plugin's own runtime (`dsh.client.runtime`) may publish modules here, so a
// half can ship a bundled React/mini-framework and resolve it by id; a request
// for a module the half did not ship fails loudly instead of returning undefined.
function requireShim(specifier) {{
  const modules = window.__DSHR_MODULES__;
  if (modules && Object.prototype.hasOwnProperty.call(modules, specifier)) {{
    return modules[specifier];
  }}
  throw new Error(
    "module '" + specifier + "' is not available in the dshr client bridge"
      + (modules ? "" : " (declare dsh.client.runtime to ship your own module table)")
  );
}}

function activateModule(module) {{
  const loaded = window.dshr.__loaded || [];
  for (const definition of loaded) {{
    const exported = definition.factory(requireShim);
    if (exported && typeof exported.apply === "function") return exported.apply(window.dshr);
  }}
  const exported = module && (module.default || module);
  if (typeof exported === "function") return exported(window.dshr);
  if (exported && typeof exported.apply === "function") return exported.apply(window.dshr);
  if (exported && typeof exported.activate === "function") return exported.activate(window.dshr);
  return undefined;
}}

import(url).then(function (module) {{
  return Promise.resolve(activateModule(module)).then(function () {{
    document.documentElement.dataset.dshrReady = "1";
    if (window.dshr.slots.list().length === 0) {{
      window.dshr.log("plugin bundle registered no slots");
    }}
  }});
}}).catch(function (error) {{
  document.documentElement.dataset.dshrReady = "error";
  window.dshr.__fail(error);
}}).finally(function () {{
  // The bridge announces `ready` (and resolves its slot frame) only once the
  // bundle activation settles, so the shell never races the registrations.
  if (window.dshr && typeof window.dshr.__frameActivated === "function") {{
    window.dshr.__frameActivated();
  }}
  {revoke}
}});
</script>
</body>
</html>
"#,
    )
}

fn escape_script(text: &str) -> String {
    // Escape `<` so no injected value can close the surrounding script element.
    text.replace('<', "\\u003c")
}

fn html_attribute(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn js_string(text: &str) -> String {
    // JSON strings are valid JS string literals.
    escape_script(&serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_owned()))
}
