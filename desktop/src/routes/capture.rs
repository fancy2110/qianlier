use super::*;

#[derive(Default)]
pub(crate) struct State;
impl Panel for State {
    fn render(&self, s: &Workspace, w: &mut Window, cx: &mut Cx) -> AnyElement {
        s.workbench(w, cx)
    }
}

pub(crate) fn start(s: &Workspace, w: &mut Window, cx: &mut Cx) {
    w.push_notification(
        s.t("Select a capture interface first", "请先选择抓包接口"),
        cx,
    );
}

pub(crate) fn packet(raw: &qianlier::model::traffic::RawTraffic) -> String {
    let mut text = format!(
        "{} → {}\n{}   {} B\n",
        raw.source, raw.destination, raw.protocol, raw.size
    );
    for layer in &raw.layers {
        text += &format!("\n▾ {}  {}\n", layer.name, layer.summary);
        for field in &layer.fields {
            text += &format!("    {}   {}\n", field.name, field.value);
        }
    }
    text + &body::hex(&raw.raw_bytes)
}
