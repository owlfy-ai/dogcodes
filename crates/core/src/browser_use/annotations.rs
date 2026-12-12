use super::chromium::Browser;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub(super) struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    fn pixels(&self, (width, height): (u32, u32)) -> Result<(f64, f64), String> {
        if !(0.0..=1.0).contains(&self.x) || !(0.0..=1.0).contains(&self.y) {
            return Err("A browser selection must be inside the page.".into());
        }
        Ok((self.x * f64::from(width), self.y * f64::from(height)))
    }
}

pub(super) async fn capture(
    browser: &mut Browser,
    start: Point,
    end: Option<Point>,
) -> Result<Value, String> {
    let mut annotation = inspect(browser, start, end, false).await?;
    screenshot(browser, &mut annotation).await?;
    Ok(annotation)
}

pub(super) async fn screenshot(
    browser: &mut Browser,
    annotation: &mut Value,
) -> Result<(), String> {
    let mut clip = annotation
        .get("clip")
        .filter(|clip| !clip.is_null())
        .cloned()
        .ok_or("There is no visible element or region at that location.")?;
    clip["scale"] = json!(1);
    let image = browser
        .call(
            "Page.captureScreenshot",
            json!({
                "format":"jpeg","quality":85,"clip":clip,"captureBeyondViewport":true,
            }),
        )
        .await?;
    annotation["image"] = image["data"].clone();
    Ok(())
}

pub(super) async fn inspect(
    browser: &mut Browser,
    start: Point,
    end: Option<Point>,
    hover: bool,
) -> Result<Value, String> {
    let (width, height) = browser.size();
    let (x, y) = start.pixels((width, height))?;
    let params = if let Some(end) = end {
        let (end_x, end_y) = end.pixels((width, height))?;
        json!({
            "x":x.min(end_x),"y":y.min(end_y),"width":(end_x-x).abs(),
            "height":(end_y-y).abs(),
        })
    } else {
        json!({"hover":hover,"x":x.min(f64::from(width) - 1.0),"y":y.min(f64::from(height) - 1.0)})
    };
    let result = browser
        .call(
            "Runtime.evaluate",
            json!({
                "expression":format!("({})({params})", include_str!("annotation.js")),
                "returnByValue":true,
            }),
        )
        .await?;
    Ok(result["result"]["value"].clone())
}
