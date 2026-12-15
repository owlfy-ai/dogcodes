//! A navigation-only explorer. The model sees no DOM, selectors, hidden fields
//! or coordinates. Every decision is checked again in a fresh isolated world.
use super::{Browser, TaskBrowser, engine};
use crate::workflow::exploration;
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;

#[derive(Deserialize)]
struct Target {
    action: String,
    label: String,
    ordinal: usize,
    x: f64,
    y: f64,
}

// Exclude forms, links (including nested links), editable text and arbitrary
// command buttons. Limit exploration to disclosure, tabs and selection controls.
const OBSERVE: &str = r"(() => {
    const result = [];
    const nodes = document.querySelectorAll('input[type=search],button,summary,[role=tab],h1,h2,h3,p,output,[role=status],[role=alert]');
    for (let i = 0; i < Math.min(nodes.length, 1024) && result.length < 48; i++) {
        const el = nodes[i];
        if (el.isContentEditable || el.closest('form,a,[inert],[hidden],[aria-hidden=true],[aria-disabled=true],button:disabled')
            || el.querySelector('a,input,textarea,select,[contenteditable]') || el.form) continue;
        const search = el.matches('input[type=search]:enabled:not([readonly])') && !el.value && !el.autocomplete.includes('password');
        if (el.matches('input') && !search) continue;
        const control = el.matches('button,summary,[role=tab]');
        if (control && !el.matches('summary,[role=tab],[role=menuitemradio],button[aria-expanded],button[aria-pressed],button[aria-haspopup],button[data-dogcodes-navigation]')) continue;
        const r = el.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2;
        if (x < 0 || y < 0 || x >= innerWidth || y >= innerHeight || !r.height || !r.width ||
            !el.checkVisibility({opacityProperty:true, visibilityProperty:true}) ||
            !el.contains(document.elementFromPoint(x,y))) continue;
        const text = el.innerText?.trim().replace(/\s+/g, ' ');
        const hint = search ? 'Search' : control && el.getAttribute('aria-label')?.trim();
        const label = hint && hint !== text ? [hint, text].filter(Boolean).join(' · ') : text;
        if (!label || label.length > 180) continue;
        result.push({action: search ? 'fill' : control ? 'click' : 'expect', label, ordinal: i, x, y});
    }
    return result;
})()";

async fn observe(
    task: &TaskBrowser,
    browser: &mut Browser,
    url: &str,
) -> Result<Vec<Target>, String> {
    if !task.allowed(None).await {
        return Err("unavailable: Browser access disabled".into());
    }
    let tree = browser.call("Page.getFrameTree", json!({})).await?;
    let frame = &tree["frameTree"]["frame"];
    if !frame["url"].as_str().is_some_and(|s| s.starts_with(url)) {
        return Err("unavailable: Page left preview".into());
    }
    let world = browser
        .call(
            "Page.createIsolatedWorld",
            json!({"frameId":frame["id"], "worldName":"dogcodes-acceptance"}),
        )
        .await?;
    let context = world["executionContextId"]
        .as_u64()
        .ok_or("unavailable: cannot isolate page")?;
    let response = browser
        .call(
            "Runtime.evaluate",
            json!({
                "contextId":context,"expression":OBSERVE,"returnByValue":true
            }),
        )
        .await?;
    serde_json::from_value(response["result"]["value"].clone())
        .map_err(|_| "unavailable: invalid preview snapshot".into())
}

fn resolve(targets: &[Target], choice: &Target) -> Result<(f64, f64), String> {
    targets
        .iter()
        .find(|item| {
            item.ordinal == choice.ordinal
                && item.action == choice.action
                && item.label == choice.label
        })
        .map(|item| (item.x, item.y))
        .ok_or_else(|| "unavailable: page changed before action".into())
}

pub(super) async fn run(
    task: &TaskBrowser,
    browser: &mut Browser,
    url: &str,
    id: &str,
) -> Result<String, String> {
    let mut history = Vec::new();
    for index in 0..exploration::MAX_ACTIONS {
        tokio::time::sleep(Duration::from_millis(if index == 0 { 1000 } else { 500 })).await;
        let targets = observe(task, browser, url).await?;
        let options: Vec<_> = targets
            .iter()
            .map(|t| (t.action.clone(), t.label.clone()))
            .collect();
        let choice = exploration::choose(id, &options, &history)
            .await
            .map_err(|err| format!("{err} · trace {}", history.join(" → ")))?;
        let item = targets
            .get(choice)
            .ok_or("unavailable: stale UI decision")?;
        let (x, y) = resolve(&observe(task, browser, url).await?, item)?;
        history.push(format!("{} {}", item.action, item.label));
        match item.action.as_str() {
            "expect" if index > 0 => {
                return Ok(format!(
                    "{id} {} · {}",
                    engine(browser),
                    history.join(" → ")
                ));
            }
            "click" | "fill" => {
                for kind in ["mousePressed", "mouseReleased"] {
                    browser
                        .call(
                            "Input.dispatchMouseEvent",
                            json!({"type":kind,"x":x,"y":y,"button":"left","clickCount":1}),
                        )
                        .await?;
                }
                if item.action == "fill" {
                    // Never type into a stale target, login field or keyboard shortcut.
                    let frame = browser.call("Page.getFrameTree", json!({})).await?;
                    let frame = &frame["frameTree"]["frame"];
                    if !frame["url"].as_str().is_some_and(|s| s.starts_with(url)) {
                        return Err("unavailable: Page left preview".into());
                    }
                    let world = browser
                        .call(
                            "Page.createIsolatedWorld",
                            json!({"frameId":frame["id"],"worldName":"dogcodes-acceptance"}),
                        )
                        .await?;
                    let value = crate::workflow::journey::search();
                    let expression = format!(
                        "(() => {{const el=document.activeElement; if(!el?.matches('input[type=search]:enabled:not([readonly])') || el.form || el.value) return false; el.value='{value}'; el.dispatchEvent(new Event('input',{{bubbles:true}}));return true;}})()"
                    );
                    let result=browser.call("Runtime.evaluate",json!({"expression":expression,"contextId":world["executionContextId"],"returnByValue":true})).await?;
                    if result["result"]["value"] != true {
                        return Err("unavailable: search target changed".into());
                    }
                }
            }
            _ => return Err("Invalid navigation action".into()),
        }
    }
    Err(format!(
        "Missing visible assertion · trace {}",
        history.join(" → ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(label: &str, ordinal: usize, x: f64) -> Target {
        Target {
            action: "click".into(),
            label: label.into(),
            ordinal,
            x,
            y: 2.0,
        }
    }
    #[test]
    fn requires_live_match_before_dispatch() {
        let selected = item("Language", 1, 3.0);
        assert!(
            resolve(
                &[item("Different", 1, 3.0), item("Language", 2, 3.0)],
                &selected
            )
            .is_err()
        );
        assert_eq!(
            resolve(&[item("Language", 1, 10.0)], &selected),
            Ok((10.0, 2.0))
        );
    }
}
