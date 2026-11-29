//! Blocking adapter work stays on the existing backend executor.
use super::*;

impl Flow {
    pub(super) fn begin(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        let id = self.id.clone();
        // Retain the controller until the reply can clean up a superseded challenge.
        let keep = cx.entity();
        crate::backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime
                    .block_on(s.ext.ssh().begin_connection(&id))
                    .map_err(|e| e.to_string())
            },
            move |p, r, w, cx| {
                let _keep = &keep;
                p.accept(r, w, cx);
            },
        );
    }
    pub(super) fn respond(
        &mut self,
        decision: Option<SshHostKeyDecision>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.closed {
            return;
        }
        let Some(step) = &self.step else {
            return;
        };
        if let Err(error) = step.validate(&self.id, self.attempt.as_deref()) {
            self.fail(error, w, cx);
            return;
        }
        match (step, decision) {
            (Step::Host(c), Some(d))
                if self.ack && (!matches!(d, SshHostKeyDecision::Save) || c.can_save) => {}
            (Step::Authentication(_), None) => {}
            _ => return,
        }
        let (attempt, challenge) = step.ids();
        let id = self.id.clone();
        let responses = self
            .responses
            .iter()
            .map(|s| f::value(s, cx))
            .collect::<Vec<_>>();
        for field in &self.responses {
            field.update(cx, |s, cx| s.set_value("", w, cx));
        }
        self.busy = true;
        let keep = cx.entity();
        crate::backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime
                    .block_on(async {
                        let ssh = s.ext.ssh();
                        match decision {
                            Some(d) => ssh.respond_host_key(&id, &attempt, &challenge, d).await,
                            None => {
                                ssh.respond_keyboard_interactive(
                                    &id, &attempt, &challenge, responses,
                                )
                                .await
                            }
                        }
                    })
                    .map_err(|e| e.to_string())
            },
            move |p, r, w, cx| {
                let _keep = &keep;
                p.accept(r, w, cx);
            },
        );
        cx.notify();
    }
    pub(super) fn cleanup(&self, step: Step, w: &mut Window, cx: &mut Context<Self>) {
        let (attempt, challenge) = step.ids();
        let id = step.connection().to_string();
        let keep = cx.entity();
        crate::backend::run(
            w,
            cx,
            move |s| {
                let ssh = s.ext.ssh();
                match step {
                    Step::Host(_) => ssh.cancel_host_key(&id, &attempt, &challenge),
                    Step::Authentication(_) => s
                        .async_runtime
                        .block_on(ssh.cancel_connection_attempt(&id, &attempt, &challenge)),
                }
                .map_err(|e| e.to_string())
            },
            move |_, r, _, _| {
                let _keep = &keep;
                if let Err(e) = r {
                    eprintln!(
                        "SSH scoped challenge cleanup failed or was already invalidated: {e}"
                    );
                }
            },
        );
    }
    pub(super) fn verify(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        let id = self.id.clone();
        let remote = self.remote;
        let keep = cx.entity();
        crate::backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime
                    .block_on(async {
                        let ssh = s.ext.ssh();
                        let details = ssh.connection_details(&id).await?;
                        let latency = if remote {
                            None
                        } else {
                            let handle = SshServiceHandle::new(&id, &id, 80, 24)
                                .with_connection_generation(details.transport_generation);
                            let result = ssh.exec(&handle, "echo ok").await?;
                            if result.exit_code != 0 {
                                return Err(SshError::Internal(format!(
                                    "SSH 测试命令退出码 {}：{}",
                                    result.exit_code, result.stderr
                                )));
                            }
                            Some(result.duration_ms)
                        };
                        Ok((details, latency))
                    })
                    .map_err(|e: SshError| e.to_string())
            },
            move |p, r, w, cx| {
                let _keep = &keep;
                p.busy = false;
                if p.closed || !p.current(cx) {
                    return;
                }
                let (details, latency) = match r {
                    Ok(v) => v,
                    Err(e) => {
                        p.fail(e, w, cx);
                        return;
                    }
                };
                p.closed = true;
                p.publish(ConnectionPhase::Connected, cx);
                let owner = cx.entity_id();
                let _ = p.parent.update(cx, |manager, cx| {
                    if manager
                        .flow
                        .as_ref()
                        .is_some_and(|f| f.entity_id() == owner)
                    {
                        manager.live = Some(details);
                        manager.testing = None;
                        if !p.remote {
                            manager.pending_result = Some((p.id.clone(), Ok(latency.unwrap_or(0))));
                        }
                        manager.load(w, cx);
                    }
                });
                crate::feedback::success(
                    if p.remote {
                        "SSH 连接成功"
                    } else {
                        "SSH 连接测试成功"
                    },
                    w,
                    cx,
                );
                p.dismiss(w, cx);
            },
        );
    }
}
