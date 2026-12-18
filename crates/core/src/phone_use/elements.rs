//! A compact, addressable view of the screen. T3 hands Agents refs through its
//! `agent-device` CLI; these refs let the `device_*` tools tap an element without
//! working out coordinates from a screenshot.
use super::Point;
use serde::Serialize;
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};

/// Enough for a dense settings screen while keeping a snapshot a few thousand tokens.
const LIMIT: usize = 250;
const TEXT_LIMIT: usize = 120;
static SCREEN_INSPECTION: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct Element {
    #[serde(rename = "ref")]
    pub reference: String,
    pub role: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub value: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// x, y, width and height as fractions of the screen.
    pub frame: [f64; 4],
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
}

/// The elements of one snapshot and the screen they were measured on, in the units
/// the platform's gesture path expects.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(super) struct Snapshot {
    pub elements: Vec<Element>,
    pub screen: (u32, u32),
    /// Elements left out past [`LIMIT`].
    pub omitted: usize,
    pub truncated_fields: bool,
}

impl Element {
    pub fn center(&self) -> Point {
        Point {
            x: (self.frame[0] + self.frame[2] / 2.0).clamp(0.0, 1.0),
            y: (self.frame[1] + self.frame[3] / 2.0).clamp(0.0, 1.0),
        }
    }
}

impl Snapshot {
    pub(super) fn stamp(&mut self) {
        use std::fmt::Write;
        let version = SCREEN_INSPECTION.fetch_add(1, Ordering::Relaxed);
        for element in &mut self.elements {
            let _ = write!(element.reference, "@{version}");
        }
    }

    pub fn find(&self, reference: &str) -> Option<&Element> {
        self.elements
            .iter()
            .find(|element| element.reference == reference)
    }

    /// One line per element, for an Agent to read.
    pub fn summary(&self) -> String {
        use std::fmt::Write as _;
        let mut text = String::new();
        for element in &self.elements {
            let _ = write!(text, "{} {}", element.reference, element.role);
            if !element.label.is_empty() {
                let _ = write!(text, " {:?}", element.label);
            }
            if !element.value.is_empty() {
                let _ = write!(text, " value={:?}", element.value);
            }
            // An id that repeats the label stays in the data but adds nothing here.
            if !element.id.is_empty() && element.id != element.label {
                let _ = write!(text, " id={:?}", element.id);
            }
            let center = element.center();
            let _ = write!(
                text,
                " at ({:.3}, {:.3}) size {:.3}×{:.3}",
                center.x, center.y, element.frame[2], element.frame[3]
            );
            if element.disabled {
                text.push_str(" disabled");
            }
            text.push('\n');
        }
        if self.omitted > 0 {
            let _ = writeln!(text, "… {} more elements not listed.", self.omitted);
        }
        if self.elements.is_empty() {
            text.push_str("No accessible elements are on screen.\n");
        }
        text
    }
}

struct Builder {
    screen: (f64, f64),
    snapshot: Snapshot,
}

impl Builder {
    fn new(width: f64, height: f64) -> Option<Self> {
        (width >= 1.0 && height >= 1.0).then(|| Self {
            screen: (width, height),
            snapshot: Snapshot::default(),
        })
    }

    /// Adds an element whose frame is in screen units; one that is off screen or empty is dropped.
    fn push(
        &mut self,
        role: &str,
        label: &str,
        value: &str,
        id: &str,
        frame: [f64; 4],
        disabled: bool,
    ) {
        let (width, height) = self.screen;
        let left = frame[0].max(0.0);
        let top = frame[1].max(0.0);
        let right = (frame[0] + frame[2]).min(width);
        let bottom = (frame[1] + frame[3]).min(height);
        if right - left < 1.0 || bottom - top < 1.0 {
            return;
        }
        if self.snapshot.elements.len() >= LIMIT {
            self.snapshot.omitted += 1;
            return;
        }
        let round = |value: f64| (value * 10_000.0).round() / 10_000.0;
        self.snapshot.truncated_fields |= [role, label, value, id]
            .iter()
            .any(|s| s.chars().take(TEXT_LIMIT + 1).count() > TEXT_LIMIT);
        let label = clean(label);
        let value = clean(value);
        let id = clean(id);
        let reference = format!("e{}", self.snapshot.elements.len() + 1);
        self.snapshot.elements.push(Element {
            reference,
            role: clean(role),
            id,
            value: if value == label { String::new() } else { value },
            label,
            frame: [
                round(left / width),
                round(top / height),
                round((right - left) / width),
                round((bottom - top) / height),
            ],
            disabled,
        });
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn finish(mut self) -> Snapshot {
        // Callers checked the screen is at least one unit on each side.
        self.snapshot.screen = (self.screen.0.round() as u32, self.screen.1.round() as u32);
        self.snapshot
    }
}

fn clean(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > TEXT_LIMIT {
        let mut short: String = text.chars().take(TEXT_LIMIT).collect();
        short.push('…');
        short
    } else {
        text
    }
}

const IOS_CONTROLS: &[&str] = &[
    "Button",
    "Cell",
    "CheckBox",
    "ComboBox",
    "Link",
    "MenuItem",
    "PopUpButton",
    "RadioButton",
    "SearchField",
    "SecureTextField",
    "Slider",
    "Stepper",
    "Switch",
    "Tab",
    "TextField",
    "TextView",
    "Toggle",
];

fn walk(node: &Value, builder: &mut Builder, frame: &dyn Fn(&Value) -> Option<[f64; 4]>) {
    let text = |key: &str| node[key].as_str().unwrap_or_default();
    let role = node["type"]
        .as_str()
        .filter(|role| !role.is_empty())
        .unwrap_or_else(|| text("role_description"));
    let (label, value, id) = (text("AXLabel"), text("AXValue"), text("AXUniqueId"));
    let named = [label, value, id]
        .iter()
        .any(|text| !text.trim().is_empty());
    if role != "Application"
        && (named || IOS_CONTROLS.contains(&role))
        && let Some(bounds) = frame(node)
    {
        builder.push(role, label, value, id, bounds, node["enabled"] == false);
    }
    for child in node["children"].as_array().into_iter().flatten() {
        walk(child, builder, frame);
    }
}

/// The accessibility tree the iOS helper reports: nested nodes with `frame` in points.
pub(super) fn ios(tree: &Value) -> Snapshot {
    let roots: Vec<&Value> = match tree {
        Value::Array(items) => items.iter().collect(),
        other => vec![other],
    };
    let frame = |node: &Value| -> Option<[f64; 4]> {
        let frame = &node["frame"];
        Some([
            frame["x"].as_f64()?,
            frame["y"].as_f64()?,
            frame["width"].as_f64()?,
            frame["height"].as_f64()?,
        ])
    };
    let (width, height) = roots.iter().filter_map(|root| frame(root)).fold(
        (0.0_f64, 0.0_f64),
        |(width, height), frame| {
            (
                width.max(frame[0] + frame[2]),
                height.max(frame[1] + frame[3]),
            )
        },
    );
    // An app that is still launching can report a tree without frames yet.
    let Some(mut builder) = Builder::new(width, height) else {
        return Snapshot::default();
    };
    for root in roots {
        walk(root, &mut builder, &frame);
    }
    builder.finish()
}

/// An `agent-device snapshot --json`: a flat list of nodes with `rect` in points
/// and the screen as `viewport`.
pub(super) fn ios_reader(data: &Value) -> Snapshot {
    let size = |key: &str| data["viewport"][key].as_f64().unwrap_or_default();
    let Some(mut builder) = Builder::new(size("width"), size("height")) else {
        return Snapshot::default();
    };
    for node in data["nodes"].as_array().into_iter().flatten() {
        let text = |key: &str| node[key].as_str().unwrap_or_default();
        let role = text("type");
        // The app itself spans the screen and only names the app.
        if node["depth"] == 0 || text("subrole") == "UIApplication" {
            continue;
        }
        let (label, value) = (text("label"), text("value"));
        if label.trim().is_empty()
            && value.trim().is_empty()
            && !(IOS_CONTROLS.contains(&role) && node["hittable"] == true)
        {
            continue;
        }
        let rect = &node["rect"];
        let (Some(x), Some(y), Some(width), Some(height)) = (
            rect["x"].as_f64(),
            rect["y"].as_f64(),
            rect["width"].as_f64(),
            rect["height"].as_f64(),
        ) else {
            continue;
        };
        builder.push(
            role,
            label,
            value,
            text("identifier"),
            [x, y, width, height],
            node["enabled"] == false,
        );
    }
    builder.finish()
}

/// A `uiautomator dump`: `<node>` elements whose `bounds` are `[x1,y1][x2,y2]` in pixels.
pub(super) fn android(xml: &str) -> Snapshot {
    android_for_app(xml, None)
}

/// Retain the full display bounds, but never turn a system dialog or a
/// background app into a candidate for an app-specific interaction.
pub(super) fn android_for_app(xml: &str, package: Option<&str>) -> Snapshot {
    let nodes: Vec<Vec<(String, String)>> = xml
        .match_indices("<node")
        .filter_map(|(start, _)| attributes(&xml[start + "<node".len()..]))
        .collect();
    let bounds = |node: &[(String, String)]| attribute(node, "bounds").and_then(parse_bounds);
    let (width, height) = nodes.iter().filter_map(|node| bounds(node)).fold(
        (0.0_f64, 0.0_f64),
        |(width, height), frame| {
            (
                width.max(frame[0] + frame[2]),
                height.max(frame[1] + frame[3]),
            )
        },
    );
    let Some(mut builder) = Builder::new(width, height) else {
        return Snapshot::default();
    };
    for node in &nodes {
        let text = |key| attribute(node, key).unwrap_or_default();
        if package.is_some_and(|p| text("package") != p) {
            continue;
        }
        let flag = |key| attribute(node, key) == Some("true");
        let class = text("class");
        let role = class.rsplit('.').next().unwrap_or(class);
        let (description, content) = (text("content-desc"), text("text"));
        let label = if description.is_empty() {
            content
        } else {
            description
        };
        let mut value = if description.is_empty() { "" } else { content }.to_owned();
        if flag("checkable") && value.is_empty() {
            value = if flag("checked") { "on" } else { "off" }.into();
        }
        let id = text("resource-id");
        let id = id.split_once(":id/").map_or(id, |(_, id)| id);
        let interactive = ["clickable", "long-clickable", "checkable", "scrollable"]
            .into_iter()
            .any(flag)
            || role.contains("EditText");
        if (interactive || !label.is_empty() || !id.is_empty())
            && let Some(frame) = bounds(node)
        {
            builder.push(role, label, &value, id, frame, text("enabled") == "false");
        }
    }
    builder.finish()
}

fn attribute<'a>(node: &'a [(String, String)], key: &str) -> Option<&'a str> {
    node.iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

/// Attributes up to the end of the start tag, decoded.
fn attributes(mut rest: &str) -> Option<Vec<(String, String)>> {
    let mut found = Vec::new();
    loop {
        rest = rest.trim_start();
        if rest.starts_with('>') || rest.starts_with("/>") {
            return Some(found);
        }
        let (name, after) = rest.split_once('=')?;
        let after = after.trim_start();
        let quote = after
            .chars()
            .next()
            .filter(|quote| *quote == '"' || *quote == '\'')?;
        let (value, remaining) = after[1..].split_once(quote)?;
        found.push((name.trim().to_owned(), unescape(value)));
        rest = remaining;
    }
}

fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let decoded = rest.find(';').and_then(|end| {
            let entity = &rest[1..end];
            let character = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                    .map(|hex| u32::from_str_radix(hex, 16))
                    .or_else(|| entity.strip_prefix('#').map(str::parse))
                    .and_then(Result::ok)
                    .and_then(char::from_u32),
            }?;
            Some((character, end + 1))
        });
        if let Some((character, length)) = decoded {
            out.push(character);
            rest = &rest[length..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

fn parse_bounds(bounds: &str) -> Option<[f64; 4]> {
    let numbers: Vec<f64> = bounds
        .split(|c: char| !(c.is_ascii_digit() || c == '-'))
        .filter(|part| !part.is_empty())
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let [left, top, right, bottom] = numbers[..] else {
        return None;
    };
    Some([left, top, right - left, bottom - top])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn close(frame: [f64; 4], expected: [f64; 4]) -> bool {
        frame
            .iter()
            .zip(expected)
            .all(|(value, expected)| (value - expected).abs() < 1e-9)
    }

    #[test]
    fn ios_tree_lists_named_and_control_nodes() {
        let tree = json!([{
            "type": "Application", "AXLabel": " ", "enabled": true,
            "frame": {"x": 0, "y": 0, "width": 400, "height": 800},
            "children": [
                {"type": "Button", "AXLabel": "Maps", "AXUniqueId": "Maps", "AXValue": "Widget", "enabled": true,
                 "frame": {"x": 20, "y": 40, "width": 100, "height": 80}, "children": []},
                {"type": "Other", "AXLabel": "", "enabled": true,
                 "frame": {"x": 0, "y": 0, "width": 400, "height": 800}, "children": [
                    {"type": "TextField", "AXLabel": null, "enabled": false,
                     "frame": {"x": 0, "y": 780, "width": 400, "height": 60}}
                ]},
                {"type": "StaticText", "AXLabel": "Gone", "frame": {"x": 500, "y": 0, "width": 10, "height": 10}}
            ]
        }]);
        let snapshot = ios(&tree);
        assert_eq!(snapshot.screen, (400, 800));
        assert_eq!(snapshot.elements.len(), 2);
        let maps = &snapshot.elements[0];
        assert_eq!(
            (
                maps.reference.as_str(),
                maps.label.as_str(),
                maps.value.as_str()
            ),
            ("e1", "Maps", "Widget")
        );
        // Kept even when it repeats the label, so device_find can match by identifier.
        assert_eq!(maps.id, "Maps");
        assert!(close(maps.frame, [0.05, 0.05, 0.25, 0.1]));
        let center = maps.center();
        assert!((center.x - 0.175).abs() < 1e-9 && (center.y - 0.1).abs() < 1e-9);
        // Clipped to the bottom edge of the screen.
        let field = &snapshot.elements[1];
        assert!(close(field.frame, [0.0, 0.975, 1.0, 0.025]));
        assert!(field.disabled);
        assert!(
            snapshot
                .summary()
                .starts_with("e1 Button \"Maps\" value=\"Widget\" at (0.175, 0.100)")
        );
    }

    #[test]
    fn android_dump_lists_labelled_and_interactive_nodes() {
        let xml = r#"<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation="0"><node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="p" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" bounds="[0,0][1080,2400]"><node index="0" text="Sign in &amp; sync" resource-id="com.example:id/login" class="android.widget.Button" content-desc="" checkable="false" checked="false" clickable="true" enabled="true" bounds="[108,240][540,480]" /><node index="1" text="" resource-id="" class="android.widget.Switch" content-desc="Wi‑Fi" checkable="true" checked="true" clickable="true" enabled="false" bounds="[0,2300][1080,2400]" /><node index="2" text="" resource-id="" class="android.view.View" content-desc="" clickable="false" enabled="true" bounds="[0,0][10,10]" /></node></hierarchy>"#;
        let snapshot = android(xml);
        assert_eq!(snapshot.screen, (1080, 2400));
        assert_eq!(snapshot.elements.len(), 2);
        let button = &snapshot.elements[0];
        assert_eq!(
            (
                button.role.as_str(),
                button.label.as_str(),
                button.id.as_str()
            ),
            ("Button", "Sign in & sync", "login")
        );
        assert!(close(button.frame, [0.1, 0.1, 0.4, 0.1]));
        let switch = &snapshot.elements[1];
        assert_eq!(
            (
                switch.label.as_str(),
                switch.value.as_str(),
                switch.disabled
            ),
            ("Wi‑Fi", "on", true)
        );
        assert_eq!(snapshot.find("e2"), Some(switch));
        assert!(snapshot.find("e3").is_none());
    }

    #[test]
    fn large_screens_are_capped_and_counted() {
        let children: Vec<_> = (0..LIMIT + 5)
            .map(|index| json!({"type":"Button","AXLabel":format!("Item {index}"),"frame":{"x":0,"y":0,"width":10,"height":10}}))
            .collect();
        let snapshot = ios(
            &json!({"type":"Application","frame":{"x":0,"y":0,"width":100,"height":100},"children":children}),
        );
        assert_eq!((snapshot.elements.len(), snapshot.omitted), (LIMIT, 5));
        assert!(
            snapshot
                .summary()
                .ends_with("… 5 more elements not listed.\n")
        );
        let empty = ios(&json!({"type":"Application"}));
        assert!(empty.elements.is_empty());
        assert_eq!(empty.summary(), "No accessible elements are on screen.\n");
    }

    #[test]
    fn reader_nodes_list_labelled_app_elements() {
        let data = json!({"viewport": {"width": 390, "height": 844}, "appBundleId": "com.apple.Preferences", "nodes": [
            {"index": 0, "type": "Other", "subrole": "UIApplication", "label": "Settings", "rect": {"x": 0, "y": 0, "width": 390, "height": 844}, "enabled": true, "depth": 0, "hittable": false, "ref": "e1"},
            {"index": 1, "type": "NavigationBar", "identifier": "Settings", "rect": {"x": 0, "y": 47, "width": 390, "height": 106}, "enabled": true, "depth": 1, "hittable": true, "ref": "e2"},
            {"index": 3, "type": "Cell", "rect": {"x": 16, "y": 153, "width": 358, "height": 90.3}, "enabled": true, "depth": 2, "hittable": true, "label": "Apple Account", "ref": "e4"},
            {"index": 6, "type": "Cell", "rect": {"x": 16, "y": 365.33, "width": 358, "height": 52}, "enabled": true, "depth": 2, "hittable": true, "label": "General", "identifier": "com.apple.settings.general", "ref": "e7"},
            {"index": 15, "type": "SearchField", "label": "Search", "value": "Search", "rect": {"x": 28, "y": 778, "width": 334, "height": 28}, "enabled": true, "depth": 2, "hittable": true, "ref": "e16"},
            {"index": 16, "type": "Button", "rect": {"x": 0, "y": 0, "width": 0, "height": 0}, "enabled": true, "depth": 2, "hittable": true}
        ]});
        let snapshot = ios_reader(&data);
        assert_eq!(snapshot.screen, (390, 844));
        let labels: Vec<_> = snapshot
            .elements
            .iter()
            .map(|element| element.label.as_str())
            .collect();
        assert_eq!(labels, ["Apple Account", "General", "Search"]);
        let general = &snapshot.elements[1];
        assert_eq!(
            (general.reference.as_str(), general.id.as_str()),
            ("e2", "com.apple.settings.general")
        );
        let center = general.center();
        assert!((center.x - 0.5).abs() < 1e-3 && (center.y - 391.33 / 844.0).abs() < 1e-3);
        assert!(ios_reader(&json!({"nodes": []})).elements.is_empty());
    }

    #[test]
    fn decodes_xml_entities() {
        assert_eq!(
            unescape("a &lt;b&gt; &#65;&#x42; &bogus; &"),
            "a <b> AB &bogus; &"
        );
        assert_eq!(parse_bounds("[1,2][11,22]"), Some([1.0, 2.0, 10.0, 20.0]));
        assert_eq!(parse_bounds("[1,2]"), None);
    }
}
