//! `natamux done`: report the stage, with an optional summary.

use super::{Ctx, output, terminal_of};
use crate::daemon::{StageActionRequest, Transport};
use crate::format::{format_task, summary_cut_notice};

pub(super) async fn report_done<T: Transport>(
    id: &str,
    stage: &Option<String>,
    summary: &Option<String>,
    json: bool,
    cx: &mut Ctx<'_, T>,
) -> Result<(), String> {
    let request = StageActionRequest {
        action: "report".into(),
        stage: stage.clone(),
        terminal: terminal_of(cx.env, id),
        summary: summary.clone(),
        ..StageActionRequest::default()
    };
    let task = cx.client.stage_action(id, &request, None).await?;
    // On stderr with --json, so stdout stays one JSON value.
    match summary_cut_notice(summary.as_deref()) {
        Some(notice) if json => cx.io.stderr(notice),
        Some(notice) => cx.io.stdout(notice),
        None => {}
    }
    output(cx.io, json, &task, || {
        format!(
            "Reported done; the checks run now.\n{}\n",
            format_task(&task)
        )
    });
    Ok(())
}
