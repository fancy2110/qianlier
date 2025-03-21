use serde::Serialize;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "event", content = "data")]
pub enum ConnectEvent {
    #[serde(rename_all = "camelCase")]
    Started { host: String, port: u32 },
    #[serde(rename_all = "camelCase")]
    Finished { id: usize },
    #[serde(rename_all = "camelCase")]
    Failed { msg: String },
}
