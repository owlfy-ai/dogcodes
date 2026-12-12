//! Native picker lives in an isolated execution world. Keep the CDP object
//! handle in Rust. The site gets no binding, message port or desktop API.
use super::chromium::Browser;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Labels {
    tools: [String; 4],
    note: String,
    attach: Option<String>,
    copy: String,
    close: String,
}

pub(super) struct Picker {
    pub id: String,
    object: String,
}

impl Picker {
    pub async fn start(browser: &mut Browser, id: String, labels: Labels) -> Result<Self, String> {
        let tree = browser.call("Page.getFrameTree", json!({})).await?;
        let world = browser
            .call(
                "Page.createIsolatedWorld",
                json!({
                    "frameId":tree["frameTree"]["frame"]["id"], "worldName":"DogCodes.Picker"
                }),
            )
            .await?;
        let context = world["executionContextId"]
            .as_i64()
            .ok_or("No page context.")?;
        let options = json!({"tools":labels.tools, "attach":labels.attach, "note":labels.note,
            "copy":labels.copy, "close":labels.close});
        let expression = format!(
            "({})({}, {options})",
            include_str!("live_picker.js"),
            include_str!("annotation.js")
        );
        let result = browser
            .call(
                "Runtime.evaluate",
                json!({
                    "contextId":context,"expression":expression,"silent":true
                }),
            )
            .await?;
        let object = result["result"]["objectId"]
            .as_str()
            .filter(|_| result["exceptionDetails"].is_null())
            .ok_or("Couldn't open the page picker.")?
            .to_owned();
        Ok(Self { id, object })
    }

    async fn invoke(&self, browser: &mut Browser, method: &str) -> Result<Value, String> {
        let reply = browser.call("Runtime.callFunctionOn", json!({
            "objectId":self.object,"functionDeclaration":format!("function(){{return this.{method}()}}"),
            "returnByValue":true,"silent":true,
        })).await?;
        if !reply["exceptionDetails"].is_null() {
            return Err("The page picker stopped responding.".into());
        }
        Ok(reply["result"]["value"].clone())
    }

    pub async fn read(&self, browser: &mut Browser) -> Result<Value, String> {
        let mut result = self.invoke(browser, "read").await?;
        if let Some(annotation) = result.get_mut("annotation") {
            super::annotations::screenshot(browser, annotation).await?;
        }
        Ok(result)
    }

    pub async fn stop(self, browser: &mut Browser) {
        let _ = self.invoke(browser, "dispose").await;
        let _ = browser
            .call("Runtime.releaseObject", json!({"objectId":self.object}))
            .await;
    }
}
